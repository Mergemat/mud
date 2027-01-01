# MUD Performance Reference

## Real-time callback budgets

Every audio callback must finish well inside `block / sample_rate` (leaving headroom for the DAW and other plugins):

| Rate / Block | Budget | Target (< 5% CPU) |
|---|---:|---:|
| 48 kHz / 128 frames | `2666.7 us` | `< 133 us` |
| 48 kHz / 64 frames | `1333.3 us` | `< 67 us` |
| 96 kHz / 64 frames | `666.7 us` | `< 33 us` |
| 192 kHz / 16 frames | `83.3 us` | `< 4.2 us` |

## Real-time DSP rules in Blood

- **Zero heap allocations in `process(mut p, mut ctx)`**: pre-allocate `mud.DelayLine`, `mud.Stft`, `mud.Convolver`, and any `Vec` buffers inside `prepare(mut p, rate)`. Use fixed-size arrays (`[Voice; 16]`, `[f64; 8]`) for polyphonic voice pools and filter banks.
- **Avoid unnecessary per-sample transcendentals**: cache filter coefficients (`Biquad.set_*`, `Svf.set`) when the smoothed frequency/Q has not changed, or only recalculate when needed.
- **Use `PluginSpec.oversample`**: set `oversample: 2u64`, `4u64`, or `8u64` for nonlinear waveshapers so `mud.Runner<P>` handles linear-phase half-band FIR up/downsampling and latency reporting automatically.
- **Reset all state cleanly**: zero filter histories, delay buffers, phase accumulators, and envelopes inside `reset(mut p)` so `mud test` reset determinism passes bit-for-bit.

## Measuring

```sh
mud bench src/plugin.blood --rate 48000 --block 64 --iterations 2000
mud bench src/plugin.blood --rate 48000 --block 64 --automate
mud bench src/plugin.blood --matrix --iterations 1000 --json
```

By default, `bench` times 5000 callbacks at 48 kHz and 128 frames after warmup. Use `--set ID=VALUE` for initial controls. With `--automate`, blocks alternate between those settings and the midpoint of each range. `--matrix` sweeps 16 combinations of 44.1, 48, 96, and 192 kHz at 16, 32, 64, and 128 frames. JSON is an object for a single run and an array for the matrix.

Check `p99_us`, `max_us`, `cpu_pct`, `deadline_misses`, and `faults`. With small blocks an FFT hop can occur in fewer than 1% of callbacks. Inspect the maximum and miss count even when the 99th percentile looks good. The timer includes OS scheduling delays.
