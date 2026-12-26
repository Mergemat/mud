# MUD Performance Reference

## Real-time callback budgets

Every audio callback must finish well inside `block / sample_rate` (leaving headroom for the DAW and other plugins):

| Rate / Block | Budget | Target (< 5% CPU) |
|---|---:|---:|
| 48 kHz / 128 frames | `2666.7 us` | `< 133 us` |
| 48 kHz / 64 frames | `1333.3 us` | `< 67 us` |
| 96 kHz / 64 frames | `666.7 us` | `< 33 us` |
| 192 kHz / 16 frames | `83.3 us` | `< 4.2 us` |

## Where the work runs

- The compiler folds constant expressions and can reuse pure calculations involving rate and tempo across a block.
- Parameter-dependent calculations can move outside channel and oversampling loops to run once per host frame. This also applies to parameters with `smooth: 0ms`. Choose smoothing for automation behavior. Disabling it does not guarantee block-rate evaluation.
- Use `fn process(l, r, ctx)` for a linked stereo detector. Shared detector work runs once per inner sample. At 4× oversampling that can mean four evaluations per host frame.
- Spectral processing can reuse invariant calculations across bins. Bin, channel and state dependencies can prevent this. The kernel prepares windows and FFT tables at reset.
- Bind a computation once when reusing it. For example, use `let wet = x |> gate` once and mix with `wet`. Repeated calls to the same named spectral stage share storage. Use distinct stage declarations for independent streams.

## Choosing quality

A choice parameter can select oversampling, FFT size or overlap. Set `offline_oversample: 8` for an 8× bounce. Use `mud render --offline` or `"offline": true` in tests to exercise offline settings.

The largest live or offline window determines each stage's reserved latency. Smaller windows can use the spare time to spread work. With `spread: true`, a stage reserves another quarter of its largest window for scheduling. Check the resulting latency with `mud show`.

## Measuring

```sh
mud bench Sound.mud --rate 48000 --block 64 --iterations 2000
mud bench Sound.mud --rate 48000 --block 64 --automate
mud bench Sound.mud --matrix --iterations 1000 --json
```

By default, bench times 5000 callbacks at 48 kHz and 128 frames after warmup. Use `--set ID=VALUE` for initial controls. With `--automate`, blocks alternate between those settings and the midpoint of each range. The matrix overrides rate and block size with 16 combinations of 44.1, 48, 96 and 192 kHz at 16, 32, 64 and 128 frames. JSON is an object for a single run and an array for the matrix.

Check `p99_us`, `max_us`, `cpu_pct`, `deadline_misses`, and `faults`. With small blocks an FFT hop can occur in fewer than 1% of callbacks. Inspect the maximum and miss count even when the 99th percentile looks good. The timer includes OS scheduling delays.
