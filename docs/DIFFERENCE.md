# Finding spectral changes

Compare time-aligned stereo files at the same sample rate and length. A is the
reference and B is the processed signal. Use `wave render --align` or the
aligned WAVs from `wave audition` when the processor adds latency. Even a
one-frame offset can create a strong high-frequency residual.

```sh
wave compare dry.wav wet.wav --hz 1000,16000 --difference diff.wav \
  --plot change.png --save all.json --json --full \
  --fields detail.loss,detail.gain,detail.peak,points
```

The printed result highlights supported changes and the two requested
frequencies. The saved JSON includes every bin. `change.png` shows the
before and after levels, relative change, and a map of the actual subtracted
audio. `diff.wav` contains the same subtraction **B − A**. The comparison
always uses the original samples, including when `--match` writes another
file with adjusted gain.

## Which measurement to use

| Question | Field | Meaning |
| --- | --- | --- |
| Did this frequency get louder? | `points[i].delta_db` | B level minus A level in dB, measured at the closest bin to the requested frequency. Inspect `hz` for the actual bin center. |
| Where is the strongest supported cut or boost? | `detail.loss`, `detail.gain` | Local peaks of magnitude change, with the bin's levels, signed ratio, frequency and supporting window count. |
| What changed even when levels stayed the same? | `points[i].residual_dbfs` | Level of the signal difference in that bin. A polarity inversion has zero magnitude change and a residual 6.02 dB above A. |
| Where should I listen? | `detail.peak` | The short window and frequency bin with the most residual energy. `at_s` is a time in seconds from frame zero. `dbfs` is a spectral level, distinct from the maximum sample amplitude. |
| Did the overall tonal balance shift? | `spectral_change` | [Broad-band levels and energy shares](BANDS.md), including a relative measure that discounts uniform gain. |

An audition includes the compact selectors under `compare.detail` and a
`change.png` figure. For a full frequency grid run `compare` on the saved
files. For level changes over time, use the [dynamics measurements](DYNAMICS.md).

A test pair at 48 kHz kept a 1 kHz sine and removed a 16 kHz sine whose
polarity differed across channels. The nearest long-window bins were
1000.488 Hz and 16000.488 Hz. The first showed less than 0.000001 dB of
change. The second showed a 145.4 dB drop to the display floor. The shorter-window peak estimate
was 16000.0 Hz. A finite drop after complete removal can result from
window leakage, roundoff and the display floor.

## Support and limits

- `detail.hz`, `a_dbfs`, `b_dbfs`, `residual_dbfs` and `delta_db` are parallel
  arrays from DC through Nyquist, inclusive. Levels have a finite floor of
  −160 dBFS. A result at that floor can represent silence or a smaller signal.
- The dense ratio is null when A falls below `input_gate_dbfs` (−120 dBFS).
  New frequencies in B can still be found in B itself and the residual.
  Ratios for complete cuts use the floor for B. If B reaches the floor,
  `points` and the cut selector mark `delta_upper_bound: true` and the
  chart prints ≤. For example, ≤−140 dB can mean complete cancellation.
  For a dense row the equivalent test is `b_dbfs[i] == floor_dbfs` and a
  finite `delta_db[i]`.
- The plotted ratio and the gain and loss selectors use a higher input
  threshold. `support_gate_dbfs` is the larger of −96 dBFS and 60 dB below
  A's strongest bin. `support_windows` counts the individual long windows
  in which A at that bin reached `window_gate_dbfs` (−96 dBFS).
- Selectors require at least 0.1 dB of change. They rank local peaks of
  absolute linear magnitude change by the size of the dB change. A tie
  within 0.01 dB favors the stronger absolute change. Each selector is null
  if nothing qualifies. A selected bin can be part of a broad or uniform
  level change. The selector alone cannot establish the type of effect.
- `detail.peak` is null at or below the floor. Its `hz` is null for diffuse
  energy such as a broadband click. To report a frequency a bin must
  contain more than 3% of the window's bin energy and exceed 16 times the
  mean bin energy. The estimate uses three adjacent Hann bins for an
  interior peak on a full window. Other eligible peaks use the bin center.
- `window_center_frame` locates the selected window. `frame` is the same
  position unless one frame carries over half the raw residual energy of
  the window, in which case `frame` and `at_s` identify that sample.
  For sustained tones, several windows may be equally loud. The reported
  time locates a strong instance and carries no onset guarantee.

## Computation

The analyzer streams through windows of the supplied slices. It packs the left
and right channels as the real and imaginary parts of one complex FFT. Adding
power at opposite frequencies cancels the cross term between channels. An
opposite-polarity stereo signal retains its energy. B − A is formed using the
complex spectra for the long estimate and the original samples for short
windows. All FFTs and accumulators use double precision.

The long estimate averages Hann-window power across time and both channels.
It divides accumulated power by the sum of squared coherent window gains,
using only complete windows. For an isolated,
bin-centered tone present equally on both channels, the level approximates
its peak amplitude in dBFS. A tone present on just one channel reads 3.01 dB
lower. DC and Nyquist have no mirrored partner and receive the corresponding
one-sided calibration. Off-bin tones can spread across neighboring bins.

At 48 kHz, ordinary clips use 32,768-point windows with 1.46484 Hz spacing.
Windows span the clip with at least 50% overlap to rounding. This avoids
introducing an artificial transition from a steady signal to silence. Short
clips use one Hann window across the available frames, padded after tapering.
The first and last samples of a long clip carry very little weight in this
estimate. For boundary clicks use `detail.peak` and the time map. The actual
sizes are reported in `fft_size`, `window_frames`, `bin_hz` and `windows`. The long FFT is capped at
65,536 points.

The time map uses shorter Hann windows. At 48 kHz its 2,048-point FFT has
a 256-frame hop (5.33 ms). `time_fft_size` and `hop_frames` give the actual
settings. A short clip can use smaller FFTs in either pass. The map uses the
full nominal window gain so padding does not amplify edge events. Individual
click levels depend on the window length.

The map stores 1,050 × 350 cells. Time runs left to right from the first
sample to the last. Row zero is DC. Vertical position increases as
`ln(1 + hz/50) / ln(1 + Nyquist/50)`. Every bin and window covers at least
one pixel. If several observations share a pixel, the strongest survives.
Storage for analysis depends on the FFT and grid sizes and stays bounded as
duration grows.

## Verification

```sh
cargo test --locked --lib lab::difference
cargo test --locked --release --lib lab::difference -- \
  --include-ignored --nocapture --test-threads=1
```

The release benchmark generates ten seconds of independent stereo noise at
48 kHz and applies `0.5 * tanh(2 * x)` to both channels. It times nine calls
to the map function including input checks, FFT planning, spectra, selectors
and the raster. File I/O, JSON export and plot drawing are outside the timer.
On an Apple M5 Pro the median was **26.83 ms**, with a range of 25.44 to
29.47 ms across nine calls on a shared development machine. The regression
suite covers silence, unity, stereo polarity, fixed gain, 10 Hz tone
separation, a removed 16 kHz tone, DC, Nyquist, single-sample clicks,
input validation and finite output from 8 through 384 kHz.
