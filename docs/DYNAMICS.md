# Finding changes in time

Use `analyze` to locate events in one clip and `compare` to measure a change
between two time-aligned clips. These commands show the most useful fields for
deciding where to listen. They assume the files from [the lab walkthrough](ANALYSIS.md).

```sh
./wave analyze out/wet.wav --json --full \
  --fields dynamics.onset_s,dynamics.max_step,dynamics.worst_mono,dynamics.warnings
./wave compare out/dry.wav out/wet.wav --json --full \
  --fields changes.typical_level_db,changes.worst_crest,changes.worst_residual
./wave analyze out/wet.wav --json --full --fields dynamics.timeline
```

For example, a `worst_residual` between 1.2 and 1.3 seconds can be heard
with 200 ms of context on either side using the following commands.

```sh
./wave listen out/dry.wav --offset 1 --seconds 0.5 --out out/dry-clip.wav
./wave listen out/wet.wav --offset 1 --seconds 0.5 --out out/wet-clip.wav
```

All intervals begin at `start_s` and stop just before `end_s`. Timestamps use
seconds from frame zero. The timeline splits the entire clip into eight parts
of nearly equal length, or one part per frame for clips shorter than eight
frames. Each row measures its own samples.

The detailed search uses consecutive 100 ms windows rounded to the nearest
frame. Read `window_ms` for the exact duration. The final window uses every
remaining sample without padding. A short final window can win a peak or
level comparison, so check its duration. The activity gate is −60 dBFS
(`gate_dbfs`). Levels use unweighted stereo RMS including DC. Use the
[top-level loudness measurements](ANALYSIS.md#time-level-and-stereo) for LUFS.

## Single-clip measurements

`analyze` returns these fields under `dynamics`. The two inputs to `compare`
include the same measurements under `a.dynamics` and `b.dynamics`.

| Field | Interpretation |
| --- | --- |
| `onset_s`, `active_end_s` | First active frame and the instant after the last. A frame is active when either channel reaches the gate in absolute value. Both fields are null if no frame qualifies. |
| `leading_quiet_s`, `trailing_quiet_s`, `longest_quiet` | Below-gate spans at each end and longest consecutive run anywhere. On an entirely quiet clip each duration spans the clip. These can overlap. |
| `loudest` | Window of maximum stereo RMS, with `rms_dbfs` and `peak_dbfs`. Null on digital silence. |
| `max_step` | Largest nonzero absolute sample-to-sample change on one channel. `delta` is a linear magnitude and `frame` identifies the second sample. Useful for tracking discontinuities. A high-frequency tone can also give large steps. |
| `first_clip`, `last_clip` | First and last samples reaching absolute amplitude 1. Each gives signed `value`, `channel` (L/R), `frame` and `at_s`. Channels are inspected left first within each frame. |
| `balance_db` | Right RMS minus left RMS in dB. Positive means louder on the right. Null if either channel is silent. |
| `mono_loss_db`, `mono_null` | Reduction in RMS when averaging L and R compared with stereo RMS. An exact cancellation gives a null dB value and `mono_null=true`. Silence gives a null dB value and `mono_null=false`. |
| `worst_mono` | Greatest mono loss in any window whose stereo RMS reaches the gate, with local Pearson L/R `correlation`. The object is null if no active window loses energy. Correlation is null for a constant channel. |
| `timeline` | Each row contains `rms_dbfs`, `peak_dbfs`, `width` and `pan`. Width is the side RMS divided by stereo RMS. Pan is (right energy − left energy) / total energy, ranging from −1 at hard left to +1 at hard right. |

Warnings describe measurable conditions. `FULL_SCALE` counts samples at or
above full scale and separately those strictly over it. Float WAVs can retain
these samples. `CHANNEL_SILENT` identifies a channel with exactly zero energy
when the other has audio. `SILENCE` identifies all-zero clips and `BELOW_GATE`
reports the peak of nonzero material below the activity gate.

`MONO_LOSS` identifies active windows where mono retains at most one quarter
of stereo power, a drop of at least 6.02 dB. If any such window cancels
completely, the code is `MONO_NULL`. In both cases `duration_s` covers all
affected windows and `null_s` counts just the exact cancellations. Check
`worst_mono` for the most affected interval. A polarity-inverted copy on one
side can give a complete null. A hard pan by itself loses only 3.01 dB.

## Comparing A and B

The `changes` object compares the original inputs before matching, without
shifting either signal. Signed differences are B minus A. A negative
`delta_db` means B is lower. Undefined ratios return JSON null.

- `joint_active_s` totals windows in which both stereo RMS values reach the
  gate. `gained_audio_s` counts windows where only B reaches it and
  `lost_audio_s` counts those where only A reaches it.
- `typical_level_db` is the median RMS change across jointly active windows.
  `level_spread_db` is the 90th percentile minus the 10th. Each window counts
  in proportion to its actual frame count. Quantiles linearly interpolate
  the two surrounding ranks. Both fields are null with no joint activity.
- `worst_level`, `worst_peak` and `worst_crest` locate the largest absolute
  changes in RMS, sample peak and peak-to-RMS ratio. Read their signed
  `delta_db`. `worst_width` and `worst_pan` use signed `delta` in the units
  above. All five search jointly active windows and return null for changes
  no larger than 1e−12 in the corresponding units.
- `worst_residual` finds the greatest RMS of the raw difference across **all**
  windows. It includes `rms_dbfs` and the normalized dot product between the
  two stereo windows as `correlation`. Identical files have no residual.
- `timeline` shows `level_delta_db`, `peak_delta_db`, `width_delta`,
  `pan_delta` and `residual_dbfs` in each time slice without gating.
  A missing dB ratio may mean one side was silent. Consult `a.dynamics` and
  `b.dynamics` for the absolute levels.

A uniform gain of 0.5 gives about −6.02 dB typical level change, zero spread
and unchanged crest. A brief spike may leave the median unchanged while
producing a large `worst_crest`. Moving a signal from hard left to hard right
leaves width unchanged and yields a pan change of +2. Reversing polarity on
both channels preserves all these levels but gives residual correlation −1.
A timing offset can also produce a large residual. Inspect the audio at the
reported time before attributing a cause.
