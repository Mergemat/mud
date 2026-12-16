# Benchmarking Wave

Use Python 3.9 or later and an existing **release** Wave executable from this
checkout. The harness uses the Python standard library. Native rendering needs
the C++ compiler used by Wave, normally `clang++`. The script uses a temporary
kernel cache and writes one JSON document to stdout. It leaves the regular
cache, plugin directories and system settings alone.

From the repository root, check the setup with a short smoke run.

```sh
python3 verification/bench.py --wave target/release/wave --smoke
```

This checks the two processing modes on Parallax and Trim at 48 kHz with
128-frame buffers. Its 64 timed callbacks per case and one pass are for testing
the harness. For publishable numbers, close other CPU-intensive jobs, let the
machine settle, keep power settings consistent and run the complete matrix.

```sh
python3 verification/bench.py --wave target/release/wave \
  --iterations 20000 --repeat 3 > wave-bench.json
```

Pass the built binary directly. The repository launcher can trigger a build.
Keep the executable and example files unchanged until the run completes.
`--wave` defaults to the checkout's `target/release/wave`. The script runs
subprocesses sequentially. It does not install or package plugins.

## Workloads

| Effect | DSP | Sample rates in Hz | Block sizes in stereo frames |
| --- | --- | --- | --- |
| [Parallax](../examples/Parallax.wave) | Modulated feedback delay with interpolation, filters and saturation | 44100, 48000, 96000, 192000 | 32, 64, 128, 256, 512 |
| [Lumen](../examples/Lumen.wave) | 2048-sample stereo spectral resonance reduction | 44100, 48000, 96000, 192000 | 32, 64, 128, 256, 512 |
| [Ember](../examples/Ember.wave) | 4× oversampled waveshaper | 44100, 48000, 96000, 192000 | 32, 64, 128, 256, 512 |
| [Trace](../examples/Trace.wave) | Parameterless unity gain, display closed | 48000 | 128 |
| [Pulse](../examples/Pulse.wave) | Tempo-synced feedback echo | 48000 | 128 |
| [Trim](../examples/Trim.wave) | Smoothed dB gain | 48000 | 128 |
| [Filter](../examples/Filter.wave) | One-pole low-pass | 48000 | 128 |
| [Sideways](../examples/Sideways.wave) | Mid/side width | 48000 | 128 |

Trace runs once at unity with no parameters. Other combinations run at
fixed defaults and with `--automate`. Automation
alternates every block between defaults and values one quarter of the way
from default to maximum. The example's normal parameter smoothing still runs.
A complete pass has 129 cases. Three passes give **387 runs, 7,740,000 timed
callbacks and 1,497,600,000 stereo frames** at 20,000 iterations. Even passes
reverse the case order to distribute early and late measurements.

For an individual case use the same underlying command as the harness.

```sh
target/release/wave --json --full bench examples/Parallax.wave \
  --rate 48000 --block 128 --iterations 20000 --automate
```

The [native benchmark](../src/verify.rs) prepares a stereo kernel, generates
two seconds of deterministic noise at amplitude 0.45 with seed 43 and warms
the kernel for at least two seconds of audio and at least 64 blocks. Timing
starts after refreshing the input buffer and selecting parameters. It ends
immediately after kernel processing. Each result includes a checksum and a
fault count. Compilation, preparation, audio I/O, host and editor costs fall
outside those callback times.

## Reading the report

The schema is `wave.performance.v2`. The following snippet prints the most
useful comparisons from a saved report.

```sh
python3 - <<'PY'
import json
from pathlib import Path
r = json.loads(Path("wave-bench.json").read_text())
s = r["summary"]
print("misses / callbacks", s["deadline_misses"], "/", s["timed_callbacks"])
print("largest individual spike, % of deadline", s["worst_run"]["max_budget_pct"])
for case in s["reference"]:
    m = case["median_of_runs"]
    mode = "automated" if case["automated"] else "fixed"
    print(case["plugin"], mode, round(m["ns_per_stereo_frame"], 2), "ns/frame",
          round(m["p99_budget_pct"], 3), "% at p99")
p = r["plugins"]["Parallax"]
print("Parallax CLI check p50 ms", p["check_wall_ms"]["p50"])
print("Parallax in-process compile p50 ms", p["median_run_compile_ns"]["p50"] / 1e6)
PY
```

- `summary.reference` gives the fixed and automated results at 48 kHz and
  128 frames. `cells` contains every case with all individual `runs`.
  `median_of_runs` takes the median of each reported statistic across runs.
  For example, its p99 is the median of per-run p99 values. Raw callback
  samples are unavailable for computing a combined percentile.
- The deadline in nanoseconds is `1e9 × block / rate`. Each duration at or
  above it counts as one miss. `mean_budget_pct`, `p99_budget_pct`, `p999_budget_pct` and
  `max_budget_pct` divide the indicated time by that deadline and multiply
  by 100. `realtime_x` divides the deadline by mean callback time.
  `ns_per_stereo_frame` divides mean callback time by block size.
- `summary.worst_run` identifies the case and pass with the highest value
  of each metric across every run, including the worst single callback.
  `summary.deadline_misses` totals the measured misses even if they occur in
  only one run. `runs_p99_at_or_above_deadline` counts runs whose p99 reached
  the deadline. `p999` denotes the 99.9th percentile. At an 8192-point FFT
  and a 16-frame block only 1 in 128 callbacks computes the transform, so
  p99 alone can miss every hop. Read `callback_ns.p999` alongside the maximum
  and miss count. No outliers are deleted.
- `environment` records the OS, CPU, tool versions, executable and script
  hashes, wall-clock timer resolution and one-minute system load at the start
  and finish where available. The report excludes hostnames, local paths,
  environment variable contents, compiler logs and audio. Match the machine,
  operating conditions and toolchain when comparing results. The scheduler
  can interrupt a timed callback. Very fast kernels can approach the clock's
  resolution. These measurements cannot predict a DAW's safe instance count.

## Compilation and rendering

Each entry in `plugins` describes one example. Times refer to independent
measurement boundaries and overlap where indicated.

| Field | Measurement |
| --- | --- |
| `check_wall_ms` | Python wall time to start a new `wave --json --full check` process, compile the example, collect output and wait for exit. Each pass discards one launch, then samples seven checks, or two in smoke mode. Python JSON parsing follows the timer. |
| `median_run_compile_ns` | Median statistics from the fixed reference case. Each run times 100 in-process frontend compilations, including file reads, checks and C++ generation. A CLI omitting `compile_ns` yields null. |
| `render_ms.cold_native_load` | Empty Wave kernel cache. Includes compiling and linking the native shared library and loading it. The OS file cache and C++ toolchain caches stay intact. |
| `render_ms.warm_native_load` | Loading the cached library from a fresh Wave process. |
| `render_ms.cold_process`, `warm_process` | Processing the entire generated stereo signal after preparation. |
| `render_ms.cold_wall`, `warm_wall` | Whole render process, including startup, frontend, native loading, signal generation, DSP, lab analysis, WAV writing and output collection. |
| `kernel_hash`, `wav_sha256` | Identity of the generated kernel and SHA-256 of the rendered stereo WAV. |

Each pass gets a separate temporary `WAVE_CACHE`. Every effect renders twice
at 48 kHz and 128 frames, with the same noise settings as above. The full run
renders two seconds each time. Smoke mode renders half a second. The harness
requires a miss on the first load, a hit on the second and hits for all
callback benchmarks. The reported WAV hash must match across all cold and
warm renders of the same effect.

## Checks and exit status

The script checks callback dimensions, warmup, ordered percentiles, finite
timings and checksum, deadline arithmetic, zero recovered faults, render
dimensions and finite samples. It checks that checksums repeat for each
condition and that the executable hash stays fixed. The CLI accepts 10 to
2,000,000 iterations with at most one billion frames per run. The 512-frame
case therefore limits the full matrix to 1,953,125 iterations. Use a positive
repeat count.

- **0** means the report passed structural and numerical checks. Inspect
  `summary.all_deadlines_met` for the observed timing result.
- **1** with `--fail-on-miss` means at least one callback reached its deadline.
  The complete report remains on stdout.
- **2** indicates invalid input or a failed measurement. Diagnostics go to
  stderr. Fix the cause and rerun before using the data.
