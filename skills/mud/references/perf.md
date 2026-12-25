# MUD Performance Reference

## Real-time callback budgets

Every audio callback must finish well inside `block / sample_rate` (leaving headroom for the DAW and other plugins):

| Rate / Block | Budget | Target (< 5% CPU) |
|---|---:|---:|
| 48 kHz / 128 frames | `2666.7 us` | `< 133 us` |
| 48 kHz / 64 frames | `1333.3 us` | `< 67 us` |
| 96 kHz / 64 frames | `666.7 us` | `< 33 us` |
| 192 kHz / 16 frames | `83.3 us` | `< 4.2 us` |

## Automatic compiler optimizations

Every `.mud` file lowers to a straight-line, zero-allocation native DSP kernel (`--opt 3`) with:
1. **Compile-time constant folding:** pure constant expressions (`gain(-9dB)`, `tau * 14Hz`, `min(1, 2)`) evaluate in `f64` during compilation.
2. **Fast `gain()`:** lowers to `exp(x * 0.11512925464970229)` (`ln(10)/20`), ~4× faster than `pow(10.0, x * 0.05)` to full `f64` precision.
3. **Block-invariant hoisting:** expressions depending only on constants, `ctx.rate`, tempo, and unsmoothed params (`{ smooth: 0ms }` or Choice/Bool) run **once per callback block** before the sample loop.
4. **Frame-invariant hoisting:** expressions depending on smoothed params run **once per host frame** before the stereo and oversampling loops (up to 16× fewer calls at 8× stereo oversampling).
5. **Single-pass explicit stereo:** `fn process(l, r)` compiles to ONE straight-line stereo body (no `for ch in 0..2` loop), so stereo-linked detectors and M/S matrices execute once per frame instead of twice.
6. **Hop-invariant hoisting:** `@spectral` expressions independent of `bin`/`state` run **once per STFT hop** instead of `2 * (N/2 + 1)` times.
7. **Precomputed spectral tables:** COLA sqrt-Hann analysis/synthesis windows and radix-2 FFT twiddles are filled once in `mud_kernel_reset()`. FFT stage `len=2` is multiply-free; `sqrt(re*re + im*im)` replaces branchy `hypot`.
8. **Slice-hoisted halfband FIRs:** polyphase 32-tap / 8-tap oversampling filters slice the ring window once per sample for LLVM vectorization.
9. **Spectral scheduling** splits FFT passes across a hop when a shorter window leaves enough delay. For a fixed window, enabling `spread: true` reserves an additional quarter-window of latency for scheduling. Both modes capture controls at the hop boundary.

## Writing fast `.mud`

- **Use `fn process(l, r, ctx)` for stereo-linked DSP:** linked compressors, limiters, and M/S processors run shared envelope/gain math once per frame instead of per channel.
- **Mark slow/setup params `{ smooth: 0ms }`:** continuous params default to `smooth: 10ms`; setting `{ smooth: 0ms }` on `attack`/`release` unlocks block-level hoisting of `exp(-1 / (ctx.rate * attack))`.
- **Hoist reciprocals:** write `let k = gain(drive); let inv = 1 / sqrt(k)` and multiply `* inv` instead of dividing `/ sqrt(k)` inside an oversampled path.
- **Avoid redundant calls:** bind `let g = gain(drive)` once; bind `let wet = x |> stage` once (a second stage call allocates a second FFT).
- **Use Choice quality selectors for heavy oversampling/STFT:** `oversample: quality, offline_oversample: 8` lets live monitoring run at 2×/4× while offline bounces run at 8×.

## Measuring

```sh
mud bench Sound.mud --rate 48000 --block 64 --iterations 2000
mud bench Sound.mud --rate 48000 --block 64 --automate --set quality=Ultra
mud bench Sound.mud --matrix --iterations 1000 --json
```

Check `p99_us`, `max_us`, `cpu_pct`, `deadline_misses`, and `faults`. With small blocks an FFT hop can occur in fewer than 1% of callbacks. Inspect the maximum and miss count even when the 99th percentile looks good. The timer includes OS scheduling delays.
