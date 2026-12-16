# Listening to a frequency range

Use `focus` to inspect one part of a recording in both time and frequency.
For example, the [spectrogram report](SPECTRAL.md) locates a large spectral
change near 3.85 seconds in the eight-second demo. Select two seconds
around that event and listen to the 2–6 kHz range.

```sh
./wave generate demo --rate 48000 --seconds 8 --out out/demo.wav
./wave focus out/demo.wav --low 2000 --high 6000 --offset 3 --seconds 2 --fft 4096 --out out/focus.wav --plot out/focus.png
./wave listen out/demo.wav --offset 3 --seconds 2 --out out/original.wav
./wave analyze out/focus.wav --json --fields peak_dbfs,rms_dbfs,correlation
```

Compare `focus.wav` with `original.wav` at the same playback gain. For a
dry/wet investigation, repeat the selection on each file with identical
settings. Keep a record of the source, sample rate, start, duration and FFT
size. A filtered clip can reveal a hiss or transient. Hearing it in isolation
does not establish whether it is audible in the full mix.

## Choosing the frequency range

Supply `0 ≤ low < high ≤ sample_rate / 2` in Hz. The FFT size must be a
power of two between 16 and 262144. Wave gives full mask gain to bin
centers inside `[low, high]`. On either side, a raised cosine tapers to
zero over four bins. A taper that reaches DC or Nyquist uses only the
available span. Selecting DC or Nyquist itself keeps that endpoint at full
gain. Selecting the entire range copies the samples exactly.

For a 48 kHz recording, choose an FFT size based on the detail you need.

| FFT size | Window duration | Bin spacing | Nominal taper on each side |
| ---: | ---: | ---: | ---: |
| 1024 | 21.33 ms | 46.875 Hz | 187.5 Hz |
| 4096 | 85.33 ms | 11.71875 Hz | 46.875 Hz |
| 16384 | 341.33 ms | 2.92969 Hz | 11.71875 Hz |

A longer window gives a narrower transition and spreads a transient farther
in time. Finite windows also mix adjacent bins. The specified passband and
stopband describe the **mask**, so the measured signal near an edge can
have intermediate gain. If the selection is very narrow, try a larger FFT
and listen again. A tapered band can contain energy from outside the
requested range. Overlapping band energy measurements need not sum to 100%.

## Reading the measurements

Use `--json --full` for exact values. The library gives times relative to
the first sample of the measured interval.

| Field | Interpretation |
| --- | --- |
| `fft_size`, `hop`, `bin_hz` | Window length and stride in samples, and spacing in Hz |
| `passband_hz`, `passband_bins` | Requested bounds and number of nonnegative bin centers inside them, endpoints included |
| `transition_hz`, `stopband_edges_hz` | Nominal width of each taper, and lower and upper outer bounds clipped to DC and Nyquist |
| `input_energy`, `output_energy` | Sums of `(L² + R²) / 2` over the measured frames before and after filtering |
| `energy_share` | Output energy divided by input energy. Multiply by 100 for a percentage |
| `rms_dbfs` | RMS across both output channels and all frames |
| `peak_dbfs`, `peak_frame`, `peak_s` | Highest absolute output sample on either channel and its earliest frame and time in seconds |
| `loudest.time_s`, `loudest.rms_dbfs` | Center and level of the loudest sliding 50 ms stereo RMS window, shortened to the clip when necessary |

For zero input energy, the share is `null`. A short selection can have a
share above one because energy from neighboring samples can enter the
interval. Zero output energy makes the dB levels, peak position and
`loudest` unavailable. The report uses `null` for these values.

The `sub_bin_band` warning means the requested width is below one bin.
The taper can still pass nearby energy even if `passband_bins` is zero.
The `short_input` warning means the filter received fewer samples than
one full window. Padding cannot recover missing signal context.

## Using the Rust library

```rust
use wave::lab::{focus_stats, isolate};

let (band_l, band_r, report) =
    isolate(&left, &right, 48_000, 4096, 2000.0, 6000.0)?;
let region = 144_000..240_000;
let clip = focus_stats(
    (&left[region.clone()], &right[region.clone()]),
    (&band_l[region.clone()], &band_r[region]),
    48_000,
)?;
```

`isolate` returns two float32 channels the same length as the input
and a report for the supplied signal. `focus_stats` remeasures a selected
region using equal-length original and filtered channels. In the example,
add three seconds to `clip["peak_s"]` to locate the sample in the source.

When processing part of a long recording, include at least one FFT window
of source context on each side where available. Round the context start
down to a multiple of the hop from sample zero. Filter first, crop both
channels to the exact interval, then measure. This reproduces the full-file
frame grid and avoids introducing artificial silence at the selection edges.

The CLI seeks directly to this region. A short selection may come from a
WAV longer than the 24-million-frame processing limit. The limit applies
to the requested interval. Invalid samples outside the decoded interval
and its context cannot affect that measurement.

In the [paired benchmark](../reports/focus.json) a 2 s selection at
327.145 s in a 500 s stereo file took 10.33 ms and 6.67 MiB, down from
65.31 ms and 189.08 MiB when decoding the entire input. All four selections
matched the earlier WAV and JSON byte for byte. The benchmark uses five
alternating runs per build, a warm file cache and a new process each time.

```sh
python3 -B verification/context/focus.py --before /path/to/earlier/wave
```

## Reconstruction and verification

Wave uses weighted overlap-add with Hann analysis and synthesis windows,
a quarter-window hop and zero padding at the ends of the source. Each
sample is covered by four windows. The squared windows sum to 1.5, so
synthesis scales the inverse FFT by `2 / (3 × fft_size)`. Wave packs
left and right into a single complex transform. A real, symmetric mask
applies the same gain to positive and negative frequencies and preserves
the phase relationship of retained stereo components.

The output has no added sample offset. This is an offline process that
uses samples on both sides of the current time. A transient can ring before
and after its original position. The working buffers scale with FFT size.
The two output channels scale with the number of input frames.

```sh
cargo test --locked --lib lab::focus::tests
cargo test --locked --release --lib lab::focus::tests::release_benchmark -- --exact --ignored --nocapture
```

Tests include direct time-domain convolution, unity reconstruction,
quadrature tones, an isolated impulse at file boundaries, silence,
invalid inputs and sample-for-sample comparisons of cropped and whole-file
processing. The release benchmark selects 2–6 kHz from ten seconds of
48 kHz stereo using a 4096-point FFT. It includes planning, allocation,
filtering, output measurements and report construction. It excludes WAV
I/O, process startup and plots.

On an Apple M5 Pro with Rust 1.100.0, three warmups and 31 measured runs
gave **14.67 ms median** and **14.91 ms at the 95th percentile**. An
independent NumPy check using separate real FFTs and measured overlap
weights compared 140 random stereo cases across seven library sample
rates. The largest absolute sample difference was 2.89 × 10⁻⁸ or less.
These measurements apply to the tested inputs and hardware.

## Compare several bands in one pass

Choose up to 16 ranges in Hz. This command measures stereo RMS changes at the harshness band and in the upper treble.

```sh
wave compare dry.wav wet.wav --bands 3000..5000,11000..18500 --plot bands.png
wave compare dry.wav wet.wav --bands 3000..5000,11000..18500 \
  --window 0..0.04,0.1..0.2 --json --fields bands.start_s,bands.low_hz,bands.gain_db
```

Use aligned, equal-length inputs at the same sample rate. An unaligned residual includes timing differences. `wave render FILE --align` compensates the plugin's declared latency. The filtered measurements use the same stereo synthesis as `focus`. Each channel pair is transformed once per hop and used for all requested masks in the batch. For large FFTs, the masks run in groups to cap the overlap buffers at 32 MiB. The renderer measures each finalized hop directly. It writes no intermediate WAV files.

- `--fft` sets the analysis and synthesis size. The default 4,096 samples gives a bin spacing of 11.71875 Hz at 48 kHz. Four-bin shoulders extend **outside** each passband. Overlapping bands cannot be summed to reconstruct overall power. A DC-to-Nyquist band uses the raw samples.
- `--window` applies after filtering. Every band appears once per window in input order. This preserves the original FFT grid, the sound before the start of a selection and the tail at its end.
- In the saved report, `bands.0.a.rms_dbfs` and `bands.0.b.rms_dbfs` are the input and output RMS values. `gain_db` is the level change. `difference_dbfs` measures the RMS of filtered B−A. An inverted waveform can have zero level change and a strong residual. `left_gain_db`, `right_gain_db`, `mid_gain_db` and `side_gain_db` resolve channel differences. Undefined ratios yield null.
- Compact JSON has `columns` and `table`. Use `--fields bands.gain_db` for an ordered column, or `--save comparison.json` for all rows, the full comparison and every Welch bin. With `--plot` the shaded areas mark the passbands. The spectral curves average Hann-windowed power. Each band value below them is the RMS of a time-domain filtered signal, so it can differ from a single line on a curve. The plotted table shows up to 16 band and time combinations.

The [Cirrus replay](../verification/trials/bands.py) measured five bands against ten separate `focus` calls. Median time over seven pairs fell from 202.1 to 77.8 ms. The [report](../reports/cirrus.json) records the inputs, measurement conventions and maximum disagreement of 4.87 × 10⁻¹³ dB. A [separate regression](../src/lab/focus.rs) covers padded edges, single samples, reversed selection order, silent channels and overlapping intervals.
