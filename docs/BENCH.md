# Benchmarking MUD

MUD benchmarks compiled native DSP kernels (`--opt 3`, zero heap allocation) directly via `mud bench` with no external harness.

## Quick usage

```sh
# Tight DAW buffer (48 kHz / 64 frames -> 1333.3 us callback budget)
./mud bench skills/mud/examples/compressor.mud --rate 48000 --block 64 --iterations 5000

# Measure parameter-smoothing / quality-switching cost
./mud bench skills/mud/examples/saturator.mud --rate 48000 --block 64 --automate

# Full 16-cell matrix (44.1 / 48 / 96 / 192 kHz x 16 / 32 / 64 / 128 frames) as JSON
./mud bench skills/mud/examples/saturator.mud --matrix --iterations 2000 --json
```

## Callback budgets

| Sample rate | Block | Budget (`block / rate`) | 1% CPU |
|---:|---:|---:|---:|
| 44.1 kHz | 64 | `1451.2 us` | `14.5 us` |
| 48 kHz | 128 | `2666.7 us` | `26.7 us` |
| 48 kHz | 64 | `1333.3 us` | `13.3 us` |
| 96 kHz | 64 | `666.7 us` | `6.7 us` |
| 192 kHz | 16 | `83.3 us` | `0.83 us` |

Read `p99_us`, `max_us`, `deadline_misses` and `faults` alongside the mean. The timer measures elapsed time around each kernel call, including any time the OS suspends the thread. With small blocks, an FFT hop can occur in fewer than 1% of callbacks. In that case even the 99th percentile can miss the busiest calls. Run enough iterations to cover many hops, and repeat the run with automation enabled.

## Automatic compiler optimizations

| Pass | What it eliminates |
|---|---|
| Compile-time constant folding | Pure constant expressions (`gain(-9dB)`, `tau * 14Hz`) fold to `f64` literals before codegen |
| Fast `gain(dB)` | Lowers to `exp(x * 0.11512925464970229)` (`ln(10)/20`), ~4× faster than `pow(10, x/20)` |
| Block-invariant hoisting | Expressions of `ctx.rate`, tempo, and `{ smooth: 0ms }` params run once per callback block |
| Frame-invariant hoisting | Expressions of smoothed params run once per host frame (outside stereo & oversample loops) |
| Single-pass explicit stereo | `fn process(l, r)` compiles to one straight-line stereo body (no channel loop; linked detectors run once) |
| Hop-invariant hoisting | `@spectral` expressions independent of `bin`/`state` run once per hop |
| Precomputed STFT tables | COLA sqrt-Hann analysis/synthesis windows and radix-2 FFT twiddles compute once in `reset()` |
| Packed stereo FFT | A forward and inverse transform cover both channels. Identical real masks apply directly to each mirrored pair of complex bins. |
| Fixed-window scheduling | At 1×, large fixed windows move part of the transform to either side of the hop boundary without adding latency. |
| Scheduled transforms | With a shorter window or explicit spreading, the kernel distributes windowing, FFT passes, bin processing and overlap-add across the hop. |
| Neighbour reads | For small fixed integer offsets the kernel duplicates the edge bins once per hop to avoid clamping every read. |
| Slice-hoisted halfband FIRs | Polyphase 32-tap / 8-tap oversampling filters slice once per sample for LLVM vectorization |

## Reference measurements (Apple Silicon, 48 kHz / 64 frames, 1000 callbacks, 1333.3 us budget)

| Plugin | Mode | Mean | p99 | CPU | Misses | Faults |
|---|---|---:|---:|---:|---:|---:|
| `skills/mud/examples/gain.mud` | 1× sample | `0.37 us` | `0.46 us` | `0.03%` | `0` | `0` |
| `skills/mud/examples/compressor.mud` | Explicit stereo comp | `1.02 us` | `1.38 us` | `0.08%` | `0` | `0` |
| `skills/mud/examples/synth.mud` | 3-voice MIDI + LP | `1.15 us` | `1.21 us` | `0.09%` | `0` | `0` |
| `skills/mud/examples/delay.mud` | Tempo stereo delay | `1.69 us` | `2.00 us` | `0.13%` | `0` | `0` |
| `skills/mud/examples/saturator.mud` | 4× asym sat + DC | `10.29 us` | `13.29 us` | `0.77%` | `0` | `0` |
| `skills/mud/examples/spectral_gate.mud` | 2048-pt STFT gate | `10.73 us` | `89.92 us` | `0.80%` | `0` | `0` |
