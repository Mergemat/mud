# Offline sweep measurements

Run the following from a checkout with a pre-change native `mud` on `PATH`. Alternatively pass its path via `--baseline`. Both builds should use the same kernel generator. The parity check includes the generated kernel hash. Comparing against the same build checks repeatability but cannot establish a speedup.

```sh
export CARGO_TARGET_DIR="$PWD/.tools/batchperf/target"
cargo build --release --bin mud --locked
python3 -B verification/sweep/benchmark.py --mud "$CARGO_TARGET_DIR/release/mud"
cargo test --locked --test sweep
cargo test --release --locked --test sweep
```

Python 3 on macOS or Linux is sufficient. The script keeps scratch files and the native kernel cache under `.tools/batchperf`. It runs standalone executables without the checkout launcher, warms both builds, alternates their execution order and compares every full JSON report and A/B WAV against the initial serial run. An independent sample-offset control and tempo automation render and an impulse response must also match. `mud analyze sweep` accepts a fixed BPM per invocation. Automation is exercised with `mud render`.

Each case reports medians of five warm launches. `--rounds N` changes this count, with at least 25 samples for the tiny sweep. Wall time includes process launch, source I/O, rendering, metering, report serialization and requested clip writes. CPU time sums user and system time across workers. Peak RSS is measured per child via `wait4` and reported in MiB. Post-run JSON parsing and file comparisons are outside the measured interval.

- Trim tests twelve gain settings on a ten-second stereo source. The tiny case runs two settings on five milliseconds.
- BandCut tests a two-dimensional spectral control grid with 44.1 and 96 kHz inputs and matched A/B clips.
- Parallax at 192 kHz exercises the conservative memory fallback for a delay plugin.
- Optional `--gnaw` adds the local AgentTrials session with twelve distortion presets, both with and without matched clips, plus a mixed-rate test with tail and 73-frame blocks. This option needs `dist/AgentTrials/p/Gnaw.mud`, its view, `out/meter/gnaw.presets.json` and `out/meter/demo.wav`.

Sweeps process sources one at a time and schedule up to four settings concurrently within each source. A single setting and batches below 32,768 source frames summed across settings run serially. The worker count is further limited by available CPU parallelism and a 256 MiB working-set estimate. That estimate covers worker copies, latency, scratch space, analysis and a conservative reserve of 120 seconds of stereo float buffers when the processor declares any delay lines. The shared source, loaded code, report, allocator overhead and OS resources are additional. A serial render can exceed this estimate.
