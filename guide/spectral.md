# Wave spectral

## FFT example

Use one `spectral N` block in place of `process` for analysis, per-bin computation and resynthesis. Choose a power of two from 128 through 8192. A complete example follows.

```wave
plugin Window "Wwin" {
    param cutoff: Hz = 4000Hz in 100Hz..18000Hz smooth 25ms;
    state weight = 1;
    spectral 2048 {
        let wanted = select(frequency < cutoff, 1, 0.125);
        weight = lerp(weight, wanted, 1 - exp(-(hop / 30ms)));
        mask = weight;
    }
}
```

## Hop and latency

Wave advances by N/4 samples, using Hann windows for analysis and synthesis. Every state is independent per channel and bin. Parameters use the value at the end of each analysis frame. The first frame includes leading silence. Native hosts normally receive N samples of latency. For aligned WAVs use `wave render FILE --align` or `wave audition FILE`. At 48 kHz, 2048 samples add 42.67 ms.

## Spread

If a large FFT overruns short host buffers, try `spectral 8192 spread { mask = 1; }`. The optional `spread` keyword divides the work across nine points on the same audio thread. The spectrum and controls are still taken at the original hop. This adds `8 × max(1, N/256)` samples. For 8192 points that means 8448 total, an extra 1.33 ms at 192 kHz. Check both `wave inspect FILE --fields fft_size,latency_samples` and `wave bench FILE --rate 192000 --block 16 --iterations 65536`. Compare `p999_budget_pct`, `max_budget_pct` and `deadline_misses`. At 192 kHz with 32 frames you have 166.67 µs for the entire graph. The measured kernel occupies only part of that. Mean CPU alone can hide bursts.

## Complex bins

- `bin` is a Float index from 0 to N/2. `frequency` and `resolution` use Hz. `hop` is a duration in ms. `channel` is 0 or 1.
- `real`, `imag` and `magnitude` are one-sided input coefficients normalized to peak amplitude. A centered unit sine has magnitude 1. For the opposite channel use `otherReal`, `otherImag` and `otherMagnitude`. Phase is `atan2(imag, real)`.
- `binMag(bin + 3)`, `binReal(bin)`, `binImag(bin)` and their `otherBinMag`, `otherBinReal`, `otherBinImag` variants read the immutable input at an **absolute** index. Fractional indices interpolate and endpoints clamp.

## Mask and phase

- Assign a linear `mask` once to preserve phase for positive gains. For complex processing assign `realOut` and `imagOut` once each. Imaginary outputs at DC and Nyquist are discarded. The engine reconstructs the conjugate bins.
- `state` stores up to 64 scalars per bin. Time-domain buffers, oscillators and sample taps require a sample processor. Pure functions, unit rules and finite-state checks apply to both modes.

Measure a known tone with `wave render FILE --align --signal sine --freq 6000 --out tone.wav`, then `wave spectrum tone.wav --hz 6000`. One impulse cannot characterize a level-dependent mask.

## Bin helpers

```wave
fn linked(k: Float) -> Float {
    return max(binMag(k), otherBinMag(k));
}
```

Use `linked(bin - 2)` inside the spectral block to read the larger stereo magnitude two bins down. In a spectral plugin, functions can see all immutable bin inputs, including the current index, channel and opposite spectrum. Calls stay in the bin loop even if you pass constants. Arguments and local variables can shadow those inputs. Pass parameters and state values explicitly. Functions cannot write per-bin state.
