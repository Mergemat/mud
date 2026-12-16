# Measure delay repeats and remaining energy

Use a single impulse to see **when** a processor responds, which channel
carries each repeat and how much energy remains. Start with the
[Parallax delay](../examples/Parallax.wave) and give the tail room to finish.
Use fresh output paths.

```sh
./wave render examples/Parallax.wave --signal impulse --rate 48000 --seconds 10 --set time=250 --set drift=0 --set feedback=0.5 --out out/echo.wav
./wave decay out/echo.wav --plot out/echo.png
./wave decay out/echo.wav --json --full --fields regular_spacing_ms,events.1,events.2,crossings.db60,warnings
```

This render includes the dry impulse at frame 0. The next two peaks are at
frames 12,000 and 24,000, or 250 and 500 ms. Later peaks can move by a few
samples as the feedback filter reshapes the signal. For the example above
the measured mean spacing is about 250.013 ms. Try `--set mix=1` on a new
render to remove the dry pulse. Use `--align` on a spectral processor if
you want to remove declared plugin latency before measuring.

The plot's upper panel shows the two channel peaks relative to the strongest
sample. Dots mark selected events. The lower panel shows how much of the
recorded energy remains at each time. The plot groups samples into columns.
Use `--json --full` for exact sample positions.

## Choosing a measurement

| Question | Fields |
| --- | --- |
| Where does the first response begin? | `onset_frame`, `onset_s` |
| Where does activity end? | `last_active_frame`, `last_active_s`, `trailing_quiet_s` |
| How much exact digital silence surrounds the signal? | `leading_silence_frames`, `trailing_silence_frames` |
| Which channel peaked and when? | `events.0.channel`, `events.0.frame`, `events.0.time_s` |
| Is the event spacing regular? | `regular_spacing_frames`, `regular_spacing_ms` |
| When does remaining energy fall by 60 dB? | `crossings.db60.elapsed_ms` from onset, `crossings.db60.time_s` from file start |
| Is the recording long enough? | `warnings`, `tail.rms_dbfs`, `tail.energy_db`, `tail.steady` |

Frames are zero-based. The activity gate is 100 dB below the strongest
absolute sample on either channel. `last_active_frame` is inclusive.
`leading_quiet_s` and `trailing_quiet_s` count time below this gate.
Very low-level samples still contribute energy. A silent recording has no
onset, events or crossings. Each silence count spans the entire recording.

### Separated peaks

The detector follows the larger absolute channel sample. A new event
requires a dip followed by a rise. The lowest intervening peak envelope
must fall to half the smaller of the two levels or lower. A roughly 1 ms
peak hold groups nearby lobes, and an event must reach −80 dB relative to
the strongest sample. Actual thresholds are in `activity_gate_dbfs`,
`event_gate_dbfs` and `event_hold_frames`.

`event_count` counts all events. The text shows up to eight of the retained
events. JSON keeps the strongest 16 in time order, preferring earlier ties.
Each row includes signed `left` and `right` values at the peak frame,
`channel` (`L`, `R`, or `both` on equal absolute levels), `peak_dbfs`,
`relative_db` and `elapsed_ms` from the first activity. Opposite polarity
across channels does not cancel in this analysis.

Spacing is the mean interval between consecutive event peaks. It is
reported only for at least three events when **every** interval is within
1% of the mean or one frame, whichever is larger. A modulated stereo
delay can have separate left and right attacks and no single spacing.
Overlapping echoes may merge. Pulses, low tones and noise can produce their
own peaks, so interpret these events in light of the input.

### Measured energy crossings

For each frame the stereo power is `P[i] = (L[i]² + R[i]²) / 2`. Wave
accumulates it backwards in double precision. At frame `k`, the remaining
energy ratio includes that frame and all subsequent frames.

```text
E[k] = sum(P[k..end]) / sum(P[0..end])
remaining_db[k] = 10 log10(E[k])
```

`crossings` contains `db6`, `db12`, `db20`, `db30`, `db40`, `db60` and
`db80`. For each drop, Wave finds the first captured frame at or below the
threshold. The row records `frame`, `time_s`, `elapsed_s`, `elapsed_ms` and
the actual `remaining_db`. When the remaining energy is exactly zero, the
row still has its time and `remaining_db` is null. A missing crossing is a
null row. No artificial zero is appended after the last frame.

An impulse can push several thresholds below their limits at once.
For example, a long train with successive amplitudes halved loses just
over 6 dB of energy immediately after the first impulse. Its −6 dB
crossing can be one sample after onset even with a long delay between
repeats. Use event spacing for the delay interval. These measurements
describe the recorded signal only. They do not establish an acoustic RT60,
extrapolate beyond the file, fit a room model or subtract background noise.

## Checking the capture

The tail window spans the final 50 ms or a quarter of the recording,
whichever is shorter, with a minimum of one frame. `tail.energy_db` compares
that window's energy with the full capture. `tail.change_db` compares it
with the preceding window. Undefined logarithms are null.

| Warning | Interpretation |
| --- | --- |
| `silent` | Both channels were zero throughout. |
| `short_capture` | Less than about 20 ms follows the onset. |
| `active_at_end` | Activity reaches the final millisecond. |
| `steady_tail_possible_noise` | The last two windows have similar energy and a persistent tail could affect the result. A sustained signal can also trigger this warning. |
| `late_crossings_sensitive_to_capture` | The final window contributes at least −80 dB of captured energy, or a steady floor at its measured level could contribute that much over the recording. |
| `possible_next_event_outside_capture` | The recording ends before another regularly spaced event could be observed. |
| `events_limited` | More than 16 events were detected. Spacing still uses all events. |

The steady-tail screen requires windows of about 5 ms or longer, a level
difference within 3 dB and final peak power within 20 dB of the mean.
It is a heuristic. Extend the render and check whether the late crossings
and last events stay put. A recording can end in silence between two
echoes, so silence alone cannot prove the response is complete.

Run `cargo test --locked --bin wave decay` to verify the finite exponential
reference, stereo echo train, thresholds, silence, quiet floor, event
selection and invalid inputs.

## Diffuse repeats and known time intervals

An effect that spreads an impulse can create hundreds of local maxima. For a 410 ms effect, start the first interval at 400 ms to include 10 ms before the nominal echo.

```sh
wave decay wet.wav --period-ms 410 --start-ms 400 --plot repeats.png --save repeats.json
wave decay wet.wav --period-ms 410 --start-ms 400 --fields periods.0.crest_db,periods.4.centroid_hz
```

Each interval uses all recorded samples from its start up to the next boundary, excluding that boundary. Absolute boundaries round to the nearest sample, ties later, so timing does not drift. The last interval can be partial. Use up to 1024 intervals. Silence and one-sided audio keep their exact positions.

- `peak_ms` and `peak_frame` are absolute. `side` is L, R, both for a nonzero tie, or null. `energy` is the sum over time of the mean of squared L/R samples.
- `rms_dbfs`, `peak_dbfs`, `crest_db`, `balance_db` (right RMS minus left in dB) and `centroid_hz` use the same conventions as `analyze`. Undefined ratios are null. The compact balance column gives L or R for a single active channel.
- `step_db` is RMS change since the previous complete interval. It is null on the first, on a partial interval or across silence. It describes the captured sound and can include echoes from several taps.
- `--plot` adds time-aligned stereo balance, crest and centroid curves. Markers sit at interval midpoints. Triangles identify unilateral audio. A hollow point marks a partial interval. The graph hides intervals more than 90 dB below the strongest interval. Raw measurements remain in `periods`.
- Compact output shows up to eight intervals. `--save` writes all rows and peak events. With `wave mcp --all-tools`, `wave_decay` accepts `period_ms` and `start_ms`.
