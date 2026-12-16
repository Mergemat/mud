# Repeating a slow callback

The [release run](../../reports/benchmarks.json) contained a single 4.448 ms
measurement for Ember at 96 kHz with 256 frames and block automation. The
deadline was 2.667 ms. That run captured elapsed time only.

On Apple Silicon macOS, run this from the checkout with a built CLI.

```sh
python3 -B verification/callbacks/run.py --wave target/release/wave --repeat 16
```

For each pair, `run.py` executes the original CLI benchmark and compiles
the same emitted kernel once for [a second driver](samples.cpp). Both
drivers use the same noise seed, channel offsets, 750 warmup blocks, 20,000
timed calls and 25% steps toward each parameter maximum. They alternate
order across repetitions. The sampled output checksum must agree exactly.
This execution check samples one output value per block.

The second driver reads the calling thread's CPU clock around the pair of
elapsed-time reads. CPU time includes two additional clock reads. Each
report records elapsed and CPU time for the same slowest wall-time block.
Separate maxima can refer to different blocks. Clock resolution, setup and
scheduling can affect each interval.

Across the [16 pairs](../../reports/callbacks.json) there were no misses in
320,000 CLI calls or 320,000 dual-clock calls. The worst CLI result was
567.125 µs. The slowest dual-clock interval took 119.500 µs of elapsed
time and 104.584 µs on the worker. This follow-up cannot identify what
caused the original miss. Keep both reports.
