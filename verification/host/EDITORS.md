# Packaged editor and callback measurements

## Meter regression

On macOS with a graphical login and a provisioned checkout, run this against
the current adapter sources and a built CLI.

```sh
MUD_ROOT="$PWD" PATH="$PWD/target/release:$PATH" python3 -B verification/host/editors.py --meters
```

Omit `MUD_ROOT` to test the adapter bundled in the CLI. This builds the small
[MeterProbe](editors/MeterProbe.mud) fixture into `.tools/hostperf/products`,
loads both native formats in isolated processes and inspects their hidden
WebKit editors. The probe checks the final transient between trace samples,
host automation during a browser gesture, partial histories across a 48 to
192 kHz switch, an 8192-frame block and immediate reopen. It also splits
one 8192-frame host quantum into 7681 and 511 frames, repeats it as 64
blocks of 128 and checks that short-block idle behavior recovers. Without
this check, a small final automation slice could prematurely clear the
input alignment history while a sustained signal was still playing. It prints JSON
without changing any timing reports. The same process-local AU factory and
silent host described below apply.

## Slow native listeners

Run the following check on macOS to test how the packaged editor behaves
when the page takes longer than a display interval to process an update.

```sh
MUD_ROOT="$PWD" PATH="$PWD/target/release:$PATH" python3 -B verification/host/editors.py --backpressure
```

The check builds BandCut and renders one second of bypassed stereo audio
per run. Only the offscreen WebKit listener is deliberately slowed. The
worker keeps feeding the actual plugin in 128-sample blocks.

| Mode | Rate | Extra listener work |
| --- | --- | --- |
| normal | 48 kHz | none |
| slow | 48 kHz | 65 ms each update |
| high_rate | 192 kHz | 36 ms each update |
| stalled | 48 kHz | 330 ms once |

The test compares bypass output and every available history sample against
the source, accounting for latency. It checks the sample clock, reported
gaps, host automation, a 1.75 single-sample peak and idle clearing. The
stall run also hides the containing view, resumes on a fresh history,
and reloads the page. A final listener signals the host with a 15 dB
control edit and waits for 300 ms. The host closes the editor during
that callback and checks the value again after reopening.

The command prints JSON without changing any timing report. `last_peak_ms`
and `idle_ms` are the times of the final nonzero peak and the first stopped
event, relative to the end of the paced render. A negative value means the
callback ran before the render ended. The page uses `performance.now()`
and the host measures the worker interval, so scheduling and the initial
JavaScript round trip contribute some uncertainty. The 300 and 380 ms
limits detect an accumulating browser queue on this workload. They apply
only to this test. The host limits delivery to one WebKit evaluation
per page at a time. It keeps the latest history and accumulates peaks
while the page is busy. A synchronous listener already running cannot
be interrupted. The test covers explicit view hiding. Window occlusion
and asynchronous work launched by a listener are outside its scope.

## Timing runs

On macOS, use a graphical login, an installed `mud` on PATH and a checkout with
JUCE, Ninja and CMake provisioned under `.tools`. Run from the repository root.

```sh
python3 -B verification/host/editors.py --quick
python3 -B verification/host/editors.py
```

The full command rebuilds Parallax and BandCut in `.tools/hostperf/products`,
checks their signatures, exported entry points and receipts, then loads each
VST3 and AUv2 in a fresh helper for each sample rate and repetition. The AU
factory exists only in that process. The host uses a hidden WKWebView with
media suspended. No DAW, audio device or installed plugin is needed. Only run
the test against trusted examples.

The full run writes [the report](../../reports/editors.json) and keeps individual
runs in `.tools/hostperf/timings.json`. Use `--summarize` to regenerate the report
without running the measurements again. The quick run uses 0.8 seconds per mode
and writes `.tools/hostperf/smoke.json`. To compare two versions, copy the first
report to `.tools/hostperf/baseline.json`, switch to the other installed CLI and
run the full command with `--baseline .tools/hostperf/baseline.json`. The optional
`baseline` section saves earlier CPU, coverage, environment and identity data.
`coverage_delta_pp` is the change from that version in percentage points.

## Workload

The normal run uses three 1.6-second trials per format and rate. Trial order
rotates the three modes and reverses product order on alternate trials.

- `closed` processes audio without creating an editor.
- `stock` opens the shipped editor and counts its ordinary state updates.
  Parallax uses the basic meters. BandCut already requests a full spectrum.
- `listeners` adds public `MUD.onAudio` and `MUD.onSpectrum` observers. They
  retain snapshots by reference for verification after timing ends.

The worker supplies stereo float32 audio at 48 and 192 kHz in 128-frame
blocks. Each channel mixes two tones with seeded noise. The host supplies
120 BPM and sets the first control to 0.625 normalized, giving Parallax a
542.5 ms delay and BandCut 15 dB depth. Each mode resets the processor and
warms it for 128 blocks. The complete measured output must match byte for
byte across modes. No rendering time is spent on a physical audio stream.

## Reading the numbers

`callback` is accumulated elapsed time in the hosted processing call as a
percentage of audio duration. It includes the format wrapper and any
preemption in the call. `worker` and `host` measure CPU time as percentages
of one logical core. The worker includes pacing. The host includes that
worker, the driver, run loop and in-process editor work. WebKit child
processes, GPU cost and physical display rendering are outside these clocks.
The `clock_floor` control runs the same paced loop with the processing call
omitted. The report leaves all costs unadjusted.

Percentages and `p99` are medians across trials. `max` is the worst elapsed
callback. Both durations use microseconds. Event counts are totals. `over`
counts calls longer than one block. `late` counts finishes beyond the
scheduled deadline, including late wake-ups. The worker runs at ordinary
priority on a shared development machine. One-minute load averages bracket
the observed trial starts.

The third run saves the same start and finish timestamps, then classifies
them after the worker stops. `started_late` entered the plugin after the
scheduled finish. `crossed` entered by the deadline and finished beyond
it. These sum to `late`. A call can fit within one whole block and still
finish late when the worker gives it only a fraction of that block.
`max_start_us` and `p99_start_us` measure delay between the nominal start
and entry into the call, including the wake-up and buffer setup.
`max_finish_late_us` gives the longest overshoot. A single stall can cause
several consecutive misses, recorded as `longest_late_streak`, because the
absolute schedule continues to advance.

Scheduling, clock scaling and background work can
move the results. These measurements cannot certify real-time deadlines.

`alloc` counts C++ allocations during the processing call on the worker.
The host verifies its counter against ordinary, array and over-aligned
`operator new` calls in a separate dynamically loaded module. The command
fails if it observes a callback allocation. C allocation APIs, other threads,
setup and teardown are outside the measurement.

## Snapshot integrity and coverage

Each retained 4096-frame snapshot carries four channels. A seeded stereo sample
identifies the end of the dry input. The test compensates the declared latency
and compares every available dry and wet sample byte for byte. It also checks
leading zero padding. `compared` counts frames including overlapping windows.
`coverage_pct` measures the union of the windows after excluding initial latency.
`uncovered`, `longest` and `max_tail` are frame counts. The last two describe the
longest gap before a window and the largest unseen suffix. `resets` counts
discontinuity flags after the first snapshot.

At 192 kHz a 4096-frame window covers 21.3 ms. Two correctly paired displays
farther apart than that leave an unseen interval. This alone does not show
queue overflow or an audio dropout. Separate `forced_stalls` runs deliberately
pause the host message loop for 240 ms while processing continues. Each run
must deliver more than 32,768 frames during the pause, signal a discontinuity,
recover correctly paired samples and preserve the rendered audio.

## Release observations

All three runs on an Apple M5 Pro used the same MUD executable and
identical Parallax and Lumen kernel and view hashes. Each covered VST3 and
AU. The first overlapped release validation and other work. The second and
third avoided new builds during the timed section. The third used the
additional counters above. System load was uncontrolled throughout.

| Metric | [Concurrent work](../../reports/editors-busy.json) | [Repeat](../../reports/editors-repeat.json) | [Start and finish](../../reports/editors.json) |
| --- | ---: | ---: | ---: |
| Timed blocks | 108,000 | 108,000 | 108,000 |
| Calls longer than a block | 0 | 0 | 0 |
| Late finishes including worker wake-up | 179 | 280 | 177 |
| C++ allocations observed in calls | 0 | 0 | 0 |
| Exact display sample comparisons | 24,418,304 | 24,290,304 | 24,455,168 |
| Uncovered frames in normal runs | 0 | 0 | 0 |
| Worst call, microseconds | 249.417 | 302.125 | 360.458 |

The shortest deadline was 666.667 µs at 192 kHz. In the third run, 175 of
the 177 late calls started after that block's deadline, two crossed it
during processing. The longest streak lasted eight blocks. Playback data
matched across modes, including the forced stalls. Neither earlier run
captured start offsets, so this breakdown applies only to the third run.

Median host CPU across eight combinations of format, plugin and rate was
2.37% of one core with the editor closed, 12.02% with the shipped editor
and 18.38% with both listeners in the third run. These CPU measurements
exclude WebKit child processes and the GPU.

In the separate [slow-listener test](../../reports/backpressure.json),
65 ms of deliberate work per update delayed the last peak to 103 ms after
the render on VST3 and 142 ms on AU. At 192 kHz the 4096-frame window lasts
just 21.33 ms. A listener doing 36 ms of work missed 99,840 VST3 frames
and 106,496 AU frames. The gap is in the retained display history. Audio
and the available display samples still matched. For an exhaustive record,
render and analyze a WAV.

The [meter probe](../../reports/meter-probe.json) captured a last-sample peak
of 1.75 and a peak of 1.90 in an 8192-frame block, checked automation,
switched sample rates and reopened on silence in both packaged formats.
It can be repeated separately with `python3 verification/host/editors.py --meters`.
