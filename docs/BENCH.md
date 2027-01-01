# Benchmarking MUD

MUD benchmarks compiled native Blood DSP kernels (`--opt 3`, zero heap allocation) directly via `mud bench` with no external harness.

## Quick usage

```sh
# Tight DAW buffer (48 kHz / 64 frames -> 1333.3 us callback budget)
./mud bench skills/mud/examples/compressor.blood --rate 48000 --block 64 --iterations 5000

# Exercise parameter changes every block
./mud bench skills/mud/examples/saturator.blood --rate 48000 --block 64 --automate

# Full 16-cell matrix (44.1 / 48 / 96 / 192 kHz x 16 / 32 / 64 / 128 frames) as JSON
./mud bench skills/mud/examples/saturator.blood --matrix --iterations 2000 --json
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

## Real-time DSP engineering guidelines

- Pre-allocate `mud.DelayLine`, `mud.Stft`, `mud.Convolver`, and scratch buffers inside `prepare(mut p, rate)`.
- Never heap-allocate inside `process(mut p, mut ctx)` (use fixed-size arrays like `[Voice; 16]` for voice pools and filter banks).
- Cache expensive filter coefficients (`Biquad.set_*`, `Svf.set`) when parameters have not changed since the previous sample.
- Use `oversample: 2 | 4 | 8` in `PluginSpec` when running nonlinearities — `mud.Runner<P>` provides zero-alloc linear-phase half-band FIR oversampling automatically.
