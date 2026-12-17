# Oversampling a MUD processor

A waveshaper can create harmonics above the host's Nyquist frequency. Those harmonics fold back into the audible band as aliases. MUD can run the entire sample processor at a higher rate and filter its output before returning to the host.

## Give the musician a quality menu

The [Drive entry file](../examples/Drive.mud) declares one host parameter and the rate policy. Its [DSP file](../examples/drive/Shape.mud) has no quality branches. An optional `view "View.html";` belongs alongside these declarations. Here is the same processor in one file for pasting into a new project.

```mud
plugin Drive "Qdrv" {
    param quality "Quality": Choice = High { Eco = 1, Normal = 2, High = 4, Ultra = 8 };
    oversample quality offline 8;
    param drive "Drive": dB = 12dB in 0dB..36dB smooth 10ms;

    process {
        observe wet = tanh(input * gain(drive));
        output = wet * 0.5;
    }
}
```

The default editor builds a plain menu. A custom editor can read `MUD.params` and call `MUD.set("quality", "High")`. The DAW can automate and restore the choice with the editor closed. The optional `offline 8` selects 8× during a host-reported non-realtime bounce, leaving the saved selection alone. Omit it to follow the live setting everywhere. Web playback and regular CLI renders follow the live menu. Save WAV, `mud render FILE --offline` and `mud audition FILE --offline` use the bounce settings.

```sh
mud inspect examples/Drive.mud --fields params.0.choices,latency_samples
mud probe examples/Drive.mud --hz 9375 --db -6 --rate 48000 --set drive=18 --vary quality=Eco,Normal,High,Ultra --fields rows.thdn_db
mud bench examples/Drive.mud --set quality=Ultra --rate 48000 --block 128 --iterations 20000
mud test examples/Drive.mud
```

Drive reports 76 samples even in Eco. MUD splits the extra delay around the processor to align each path. A change primes the new interpolator from recent input, transfers channel state, phase and ramp timing, allows the output filter to fill, then crossfades for 5 ms (minimum 64 frames). One path runs in steady state. A second preallocated path runs during transitions. Repeated requests are coalesced until the fade completes.

Use a fixed rate for `buffer` delay lines. Their histories cannot be copied and resampled at bounded cost on a mode change. For selectable rates, the compiler counts the two most expensive factors together. Recompute rate-dependent coefficients from `samplerate`.

### Measured on Drive

The symmetric saturator produces odd harmonics. At 9,375 Hz even the third harmonic exceeds the 24 kHz Nyquist limit. The probe measures residual energy relative to the fundamental. It includes aliasing and numerical noise. The result depends on the input and drive.

| Selection | Residual (dB) | Mean callback budget | 99.9th percentile budget |
|---|---:|---:|---:|
| Eco | −10.46 | 0.050% | 0.072% |
| Normal | −31.67 | 0.143% | 0.369% |
| High | −65.05 | 0.240% | 0.506% |
| Ultra | −104.82 | 0.433% | 0.958% |
| High ↔ Ultra with drive automation | — | 0.925% | 1.667% |

The CPU columns measure the stereo kernel on an Apple M5 Pro at 48 kHz, 128 frames. Each number is the median of three 20,000-block runs with the bench command above and the indicated selection. For the last row use `--set quality=High --automate`. The benchmark alternates requests every block, also changing drive from 12 to 18 dB. All 300,000 measured blocks met the deadline. Host and editor costs are separate.

## Choose a fixed rate

Save this example as `Drive.mud`.

```mud
plugin Drive "Osdr" {
    oversample 4;
    param drive: Float = 8 in 1..16 smooth 5ms;
    param mix: Float = 1 in 0..1 smooth 5ms;

    process {
        observe wet = tanh(input * drive);
        output = lerp(input, wet, mix);
    }
}
```

The dry and wet sides of this mix share the same resampling filters. The `wet` observation also binds an immutable local. A later statement sees the value captured there, even if the expression read a state cell that has since changed. The tap can be recorded independently.

```sh
mud inspect Drive.mud --json --fields oversample,fft_size,latency_samples
mud render Drive.mud --signal demo --align --out mix.wav
mud render Drive.mud --signal demo --align --tap wet --out wet.wav
mud bench Drive.mud --rate 48000 --block 128 --iterations 20000
```

## Timing and state

| Declaration | DSP rate at 48 kHz | Input to output latency | Time at 48 kHz | Generated signal to output |
|---|---:|---:|---:|---:|
| Omitted or `oversample 1;` | 48 kHz | 0 frames | 0 ms | 0 frames |
| `oversample 2;` | 96 kHz | 64 frames | 1.333 ms | 32 frames |
| `oversample 4;` | 192 kHz | 72 frames | 1.500 ms | 36 frames |
| `oversample 8;` | 384 kHz | 76 frames | 1.583 ms | 38 frames |
| `oversample 16;` | 768 kHz | 78 frames | 1.625 ms | 39 frames |
| `oversample 32;` | 1536 kHz | 79 frames | 1.646 ms | 39.5 frames |

All frame counts in this table are at the host rate. They specify group delay. A linear-phase filter can ring on both sides of the aligned impulse peak. Plan for a short tail when capturing raw output. `mud render --align` compensates the full input-to-output delay. Native products report the same delay to the host. A signal generated entirely inside the processor, such as an oscillator, passes through only the output filter. Its delay is half the reported total.

- Declare a factor once for the whole effect, including standalone and named spectral stages. See [spectral quality](#spectral-quality).
- `samplerate` gives the internal rate. `input` and `other` receive synchronized interpolated samples. In mono they refer to the same signal. Each channel owns its state and buffers. One state update per tick runs once per internal sample.
- A delay specified in milliseconds keeps its duration. The smallest causal delay is one internal sample. Oscillator frequency, host tempo, `beat` and parameter smoothing times retain their physical units. Recalculate filter coefficients from `samplerate` if their intended cutoff is in Hz.
- A control event takes effect at the first internal tick for its host frame. Smoothing starts on that tick. The audio input has already passed through the interpolation filter. Control changes and input-independent signals travel through the output filter from that point.
- Each active observation uses an independent copy of the output filter. This yields one tap sample per host frame with the same timing as output. A newly selected tap starts with empty filter history. Keep tracing the same tap across blocks for continuous output.
- Total declared delay storage is limited to 120 seconds per channel divided by the factor. At 4× the total is 30 seconds. The existing 60-second per-buffer maximum also applies. The compiler weights the expanded process instruction count by the factor against the 65,536 instructions per host sample limit.
- `oversample` gives the default. `oversample_param` identifies a live menu. `oversample_offline` reports a constant rate override. `offline_quality` includes all overrides.

## Spectral quality

[LumenQuality](../examples/LumenQuality.mud) exposes six independent menus. Its live defaults are 1×, 2048 samples and overlap 4. Its bounce defaults are 4×, 4096 samples and overlap 8. Both update every 512 host samples. The bounce doubles frequency resolution. Its internal FFT uses 16,384 points.

- Increase the window for closer frequency spacing. The longest option sets the stage delay even on a shorter setting.
- Increase overlap to update gains more frequently without changing bin spacing. This costs more CPU.
- Increase oversampling to limit aliasing from nonlinear steps. It scales the FFT length with sample rate, so it does not improve bin spacing on its own.

The example reserves 4096 samples for the longest window, 128 for spread and 72 for filtering. That is 4296 samples or 89.5 ms at 48 kHz. For lower monitoring latency offer smaller windows or remove spread after measuring callback peaks.

```sh
mud inspect examples/LumenQuality.mud --fields spectral_stages,offline_quality,latency_samples
mud render examples/LumenQuality.mud --signal demo --align --offline --set exportWindow=Short --out bounce.wav
mud bench examples/LumenQuality.mud --block 64 --automate
```

The engine prepares two paths, FFT tables and storage before playback. When a menu changes it copies state by frequency, fills the incoming path and crossfades. A new change during that transition waits for completion. The latest request wins. A fresh offline render starts at the selected quality immediately. Fixed transform windows use host samples even in an oversampled chain. When moving an older fixed 4× named transform to this contract, divide its former internal size by four to preserve frequency spacing.

### Measured spectral cost

Apple M5 Pro, macOS 27.2.1, 48 kHz stereo, 64 frames per callback, 8192 measured callbacks per run after warmup. Each callback has 1333.33 µs. These figures measure the native kernel alone. Host scheduling and editor rendering have separate costs.

| Settings | Mean | 99.9th percentile | Worst | Misses |
| --- | ---: | ---: | ---: | ---: |
| Live defaults | 4.27 µs | 57.46 µs | 98.58 µs | 0 |
| Bounce settings selected live | 37.61 µs | 236.29 µs | 305.13 µs | 0 |
| All parameters alternate every block | 73.50 µs | 253.67 µs | 366.58 µs | 0 |

```sh
mud bench examples/LumenQuality.mud --rate 48000 --block 64 --iterations 8192
mud bench examples/LumenQuality.mud --rate 48000 --block 64 --iterations 8192 --set rate=Quad --set window=Deep --set density=Fast
mud bench examples/LumenQuality.mud --rate 48000 --block 64 --iterations 8192 --automate
```

## Filters

The 2× path uses one pair of symmetric, linear-phase half-band FIR filters. The 4× path adds a shorter pair between 2× and 4×. Each further doubling repeats the shorter pair. The even interpolation branch is a delay. The odd branch shares coefficients across symmetric sample pairs. The decimator emits only even-indexed results, combining the center sample with the preceding odd samples. Both interpolation phases have unity DC gain.

The design below uses host sample rate **F**. For example, at 48 kHz the main passband ends at 21.6 kHz and the stopband begins at 26.4 kHz. Frequencies near host Nyquist are deliberately in the transition band.

| Stage | FIR length including zero endpoints | Passband end | Stopband start | Single-filter stopband attenuation | One-way delay |
|---|---:|---:|---:|---:|---:|
| F ↔ 2F | 129 | 0.45 F | 0.55 F | ≈98.6 dB | 32 host frames |
| 2F ↔ 4F | 33 | 0.50 F | 1.50 F | ≈131 dB | 4 host frames |

The table describes the stored coefficients evaluated in double precision. Filter stopband attenuation does not predict total alias reduction from arbitrary DSP. A steep nonlinearity can already generate aliases at the internal rate. Discontinuities, feedback and strong drive can still be audible. Compare factors using the intended signal and amount of drive.

Processing uses mirrored histories and fixed work arrays in the kernel. Blocks are processed in chunks of at most 128 host frames. Chunk boundaries add no buffering delay. Reset clears filter history. The audio callback takes no locks and allocates no memory. The same C++17 code runs in native and WebAssembly builds.

### Reproducing the coefficients

The constants in [oversample.inc](../src/compiler/oversample.inc) are fixed at compile time. This offline recipe uses NumPy and SciPy 1.18.1. MUD itself has no filter-design dependency.

```python
import numpy as np
from scipy import signal

for n, edge in [(32, .45), (8, .25)]:
    h = signal.remez(4*n + 1, [0, edge, 1-edge, 1], [1, 0],
                     fs=2, grid_density=48)
    odd = h[1::2] / h[1::2].sum()
    coeff = odd[:n].astype(np.float32)
    print([f"{v:.10e}f" for v in coeff])
    h[::2] = 0
    h[2*n] = .5
    h[1::2] = np.r_[coeff, coeff[::-1]] * .5
    f, response = signal.freqz(h, worN=65536, fs=2)
    print("stopband dB", 20*np.log10(abs(response[f >= 1-edge]).max()))
```

## Verification

Run from the repository root. The native tests compile fresh C++ with allocator hooks. The independent [audio checks](../verification/oversampling/run.py) use NumPy and SciPy to compare emitted kernels and rendered WAV files with analytic references.

```sh
cargo test --locked --lib compiler
MUD_SANITIZE=1 cargo test --locked --lib compiler::tests::native_kernel_contract
cargo build --release --locked
python3 verification/oversampling/run.py --mud target/release/mud --json
```

Across 162 WAV renders at 44.1, 48 and 96 kHz, the measured worst absolute gain error of the full passthrough path was below **0.00021 dB** through 90% of host Nyquist. The test also checks callback partitioning, mono and stereo, tap timing, delay repeats, oscillator pitch, retriggered ramps and reset. For `tanh(8 * input)` on 0.6 peak sine waves at 3085/16384 and 3307/16384 cycles per host sample, the minimum measured reduction in residual power relative to the fundamental was **18.07 dB at 2×** and **46.06 dB at 4×**, compared with 1×. The first generated odd harmonic lies above host Nyquist for both test tones.

A separate WebAssembly check used `web/build.py` and Node, processing the same impulse in blocks of 31 and 2048 frames. Output was identical for both partitions. The 2× and 4× impulse peaks were at 64 and 72 frames. Squaring a unity-peak 18 kHz cosine at 48 kHz produced a 12 kHz alias at −6.02 dBFS at 1× and −108.24 dBFS at both higher factors. The measurement used a coherent projection over 4320 frames after discarding the first 480.

### ARM64 half-band comparison

The Clang ARM64 kernel reads four unaligned samples at a time from each
end of a symmetric FIR. Reversing the second group preserves the four
original accumulation chains and the final addition order. Other
architectures still use the scalar expression. No filter coefficients,
state sizes or latency changed.

On the M5 Pro, [five paired runs](../reports/fir.json) at 48 kHz used
256 warm-up calls followed by 8,192 timed stereo blocks per implementation.
Execution order alternated on every block. These are medians of the five
means for 128-frame buffers. The [driver](../verification/oversampling/paired.cpp)
checks every sample outside the timed region.

| Effect | Original µs | ARM64 µs | Reduction |
| --- | ---: | ---: | ---: |
| Cubic 2× | 2.765 | 1.570 | 43.2% |
| Cubic 4× | 4.928 | 3.251 | 34.0% |
| Ember 4× | 9.180 | 7.447 | 18.9% |
| Ember 4× automated | 11.250 | 9.536 | 15.2% |

All 16 combinations of effect, automation and buffer size improved
on this machine. The separate edge pass matched 2,037,308 samples and
96,749 recoveries on deliberately invalid data over 8,000 callbacks.
Sanitized and contraction-disabled runs passed the same preflight.
For this experiment the original kernels were byte-identical to the
scalar fallback. To make that check on a previous binary, add
`--baseline PATH`. The default isolates the FIR using just the current CLI.

```sh
python3 verification/oversampling/paired.py
python3 verification/oversampling/paired.py --sanitize
python3 verification/oversampling/paired.py --verify --contract off
```

### Earlier Drive baseline

On an Apple M5 Pro, the release CLI ran the fixed [Drive fixture](../verification/oversampling/Drive.mud) with each factor inserted just inside the plugin. This fixture uses `tanh(input * 8)` with no controls or active tracing. Each cell is the median of three runs of 20,000 stereo callbacks with 128 frames per block. The measurements cover the native kernel on a shared development machine and exclude the host and UI.

| Host rate | Factor | Callback p50 | Callback p99 | Mean time per stereo frame | Mean deadline budget |
|---|---:|---:|---:|---:|---:|
| 48 kHz | 1× | 0.834 µs | 1.125 µs | 6.72 ns | 0.032% |
| 48 kHz | 2× | 4.708 µs | 10.292 µs | 39.26 ns | 0.188% |
| 48 kHz | 4× | 8.042 µs | 15.291 µs | 64.47 ns | 0.309% |
| 192 kHz | 1× | 0.834 µs | 1.125 µs | 6.73 ns | 0.129% |
| 192 kHz | 2× | 4.583 µs | 8.167 µs | 36.94 ns | 0.709% |
| 192 kHz | 4× | 7.875 µs | 13.375 µs | 63.26 ns | 1.215% |

All 360,000 measured callbacks completed with zero reported deadline misses and zero numeric recoveries. Scheduling and CPU frequency can change these numbers. Recheck in the target environment with the actual effect.

```python
import os, subprocess, tempfile
from pathlib import Path

source = Path("verification/oversampling/Drive.mud").read_text()
with tempfile.TemporaryDirectory() as tmp:
    env = dict(os.environ, MUD_ROOT=str(Path.cwd()), MUD_CACHE=tmp+"/cache")
    path = Path(tmp) / "Drive.mud"
    for factor in (1, 2, 4):
        path.write_text(source.replace("{", f"{{\n    oversample {factor};", 1))
        for rate in (48000, 192000):
            print(factor, rate, flush=True)
            for _ in range(3):
                subprocess.run(["target/release/mud", "--json", "--full", "bench",
                                path, "--rate", str(rate), "--block", "128",
                                "--iterations", "20000"], env=env, check=True)
```
