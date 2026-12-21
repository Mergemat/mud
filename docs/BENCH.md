# Benchmarking MUD

For a single project run `mud bench Sound.mud --matrix --automate --save out/timing.json`. The CLI prepares each combination of 44.1, 48, 96 and 192 kHz with 16, 32, 64 and 128 frames. The default is 20,000 timed callbacks per row after warmup. Omit `--automate` for steady controls. Use `--rate` and `--block` in place of `--matrix` to repeat one row.

The percentages use the callback deadline, block size divided by host rate. Look at the maximum and deadline misses alongside the mean. These measurements cover the in-process stereo kernel. Host work and other plugins also need time. Record competing load when comparing runs.

On macOS, `mud bench` runs in real time by default. Use
`mud bench Sound.mud --rate 192000 --block 16 --automate` to check a tight
deadline. A private worker requests real-time scheduling. Each callback has
an absolute release time, including after an overrun. `wake_ns` measures
wakeup delay and `response_ns` runs from scheduled release through completion.
`deadline_misses` counts late finishes, including wakeup delay.
`kernel_deadline_misses` counts calls whose processing alone took at least
one full period. `max_response_budget_pct` shows the worst finish.

Allow the audio duration plus warmup, about five minutes for the default
matrix. Real-time mode supports callback periods from 50 µs to 50 ms.
If scheduling fails, MUD reports the error. The explicit `--realtime`
flag also requests this mode and requires macOS.

Use `mud bench Sound.mud --unpaced` for a back-to-back stress test. This is
the default outside macOS. Each deadline covers elapsed time inside the
callback, including interruptions. The JSON field `realtime` identifies the
mode. Both modes exclude device I/O and the rest of the host. On macOS,
`callback_cpu_ns` and `cpu_deadline_misses` also report time spent on the
calling thread. A wall miss with CPU time below budget can reflect preemption.

## Repository benchmarks

Use Python 3.9 or later and an existing **release** MUD executable from this
checkout. The harness uses the Python standard library and passes `--unpaced` to compare throughput across builds. Native rendering needs
the C++ compiler used by MUD, normally `clang++`. The script uses a temporary
kernel cache and writes one JSON document to stdout. It leaves the regular
cache, plugin directories and system settings alone.

From the repository root, check the setup with a short smoke run.

```sh
python3 verification/bench.py --mud target/release/mud --smoke
```

This checks the two processing modes on Parallax and Trim at 48 kHz with
128-frame buffers. Its 64 timed callbacks per case and one pass are for testing
the harness. For publishable numbers, close other CPU-intensive jobs, let the
machine settle, keep power settings consistent and run the complete matrix.

```sh
python3 verification/bench.py --mud target/release/mud \
  --iterations 20000 --repeat 3 > mud-bench.json
```

Pass the built binary directly. The repository launcher can trigger a build.
Keep the executable and example files unchanged until the run completes.
`--mud` defaults to the checkout's `target/release/mud`. The script runs
subprocesses sequentially. It does not install or package plugins.

For one plugin use `mud bench Sound.mud --rate 48000 --block 128 --automate`.
At these settings a block has 2.67 ms. Check the 99.9th percentile and
deadline misses alongside the mean. These timings cover the stereo kernel.
Measure the packaged plugin with its editor open to include host and display
costs. Reproduce a multi-instance load with the [host harness](../verification/host/CHAIN.md).

## Trace a callback

Run `mud inspect Sound.mud --rate 96000 --block 64 --fields workload` before
timing. Use the same `--set id=value` options for inspection and benchmarking.
`--offline` on inspection resolves the bounce selectors. Top-level metadata
keeps the nominal defaults at 48 kHz. The workload reports the selected
internal sample rate, frames per host block and latency in host frames.
Each stage call gets a separate row. FFT sizes, hops and `slot_spacing_samples`
use internal samples. `work_slots` counts scheduled steps per hop. For example,
an 8192-point spread mask runs 32 steps at 16-sample intervals. Larger host
blocks can contain multiple steps. The hop still determines when MUD captures
input and controls.
Bin visits include DC and Nyquist. A true `linked_mask` means the stereo
kernel can share the mask while the channel histories and input allow it.
These counts describe processing structure. Measure elapsed time separately.

Run both a steady preset and `--automate`. The latter alternates two parameter
vectors every block. It reports an `alternate_workload` when the processing
grid changes. The live quality transition can process both paths at once.
A successful command with `deadline_met=false` still measured a miss.
Inspect `deadline_misses`, `p999_budget_pct` and `max_budget_pct`, repeat
any suspect run, and check for silence before accepting the result.
