# Control scheduling checks

Compare two Wave CLIs that can both compile the fixtures. Keep the old executable before rebuilding and run the following from the project root.

```sh
python3 verification/controls/run.py \
  --baseline /path/to/previous/wave --wave target/release/wave \
  --repeat 5 --iterations 4096 > controls.json
```

The Python 3 script needs a C++17 compiler (`WAVE_CXX`, default `clang++`). It generates temporary Wave sources and uses the public `emit` command. Each program runs the two generated headers in the same process with Wave's native optimization flags. The JSON includes kernel hashes and header sizes in bytes.

- **Bank** combines 16 state-variable filters, an envelope, a short feedback delay and saturation at 4× oversampling. Its 35 smoothed parameters include a wet mix that does not change any filter coefficient.
- **EQ** and **Spread** apply eight adjustable gains across a 128-point spectral frame. The two programs use ordinary and spread processing, respectively. The mix, depth and eight trims ramp at the input sample rate.

Use `--with-lumen` to include the 2048-point linked spectral detector.
The compiler and settings for each run are stored with the measurements.
The paired harness asserts exact PCM within the specific pair under test.
The original control optimization, hop scheduling and stereo linking used
different baselines. Their speedups do not combine into one multiplier.

Before timing, the harness compares 241 irregular callbacks at each of 44.1, 48 and 192 kHz. It exercises pending resets, repeated preparation, changing stereo layouts, controls, tempo and null parameter pointers. Every output sample must be bit-identical and both fault counters must remain zero, including warmup and measured calls.

At 192 kHz with 32 frames the modes are steady values, mix-only automation, one frequency or EQ trim, and all knobs. Target changes alternate every callback. The Bank tail case sets the envelope release to 2 ms, excites the processor with noise below 4e−35 during warmup, then feeds silence with continuing mix automation. The 48 kHz mix case uses 128 frames and one quarter as many calls. Each pass warms up for 128 blocks. Execution order alternates on every measured pair and flips between runs.

The timer surrounds the stereo kernel call. Reported mean, p50 and p99 are medians of the repeat statistics in nanoseconds. Maxima and deadline overrun counts cover all measured calls. Speedup divides the baseline mean by the candidate mean. These timings include scheduling jitter and timer overhead. They exclude host wrappers and use the process's default floating-point environment. Inspect tails as well as averages. A finite test does not establish a hard real-time bound.

For automation offset, tap, oversampling and spectral boundary regressions, run `cargo test --release --locked --test control_rates`.
