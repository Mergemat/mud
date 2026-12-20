# MUD spectral

## Stages

`x |> f(a) |> g` means `g(f(x, a))`. A pipe takes the expression on its left as the first argument. Arithmetic binds first. Use `let` to share a result or branch.

```mud
plugin Shape "Shp7" {
    spectral tame 1024 {
        mask = select(frequency > 5000Hz, 0.5, 1);
    }
    process {
        let wet = input |> tanh |> tame;
        output = lerp(input, wet, 0.75);
    }
}
```

Each call owns its FFT, inverse and per-bin state. A named stage takes one Float and can read plugin parameters. Use it from process or a helper. MUD aligns dry and wet signal paths and reports total latency. For independent rate, window and overlap menus see [Hop and latency](spectral.md#hop-and-latency). See `mud inspect FILE --fields spectral_stages,latency_samples`.

## FFT example

Use one `spectral N` block in place of `process` for analysis, per-bin computation and resynthesis. Choose a power of two from 128 through 8192. A complete example follows.

```mud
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

`N` is the window in host samples. With Hann windows, `overlap` 4 (default), 8 or 16 advances by N/4, N/8 or N/16. At 48 kHz, 2048 gives 23.44 Hz bins. Overlap 8 updates every 5.33 ms. Oversampling scales the internal FFT and rate together, preserving both numbers.

```mud
plugin Detail "Dta7" {
    param rate: Choice = Eco { Eco=1, Fine=2, High=4 };
    param size: Choice = Live { Live=512, Long=2048 };
    param step: Choice = Low { Low=4, High=8 };
    oversample rate offline 4;
    spectral size offline 2048 overlap step offline 8 { mask = 1; }
}
```

Use a second Choice instead of any offline number for a bounce menu. Its values must exist in the live menu. Omit offline to follow playback. Same options on named stages. Each reserves its longest window plus optional spread. MUD adds filter delay once. Check `mud inspect FILE --fields spectral_stages,offline_quality,latency_samples`. Render with `--offline --align`.

## Spread

If a large FFT overruns short host buffers, try `spectral 8192 spread { mask = 1; }`. The optional `spread` keyword divides the work across nine points on the same audio thread. The spectrum and controls are still taken at the original hop. This adds `8 × max(1, N/256)` samples. At 1× with N fixed to 8192 that means 8448 total, an extra 1.33 ms at 192 kHz. Check both `mud inspect FILE --fields fft_size,latency_samples` and `mud bench FILE --rate 192000 --block 16 --iterations 65536`. Compare `p999_budget_pct`, `max_budget_pct` and `deadline_misses`. At 192 kHz with 32 frames you have 166.67 µs for the entire graph. The measured kernel occupies only part of that. Mean CPU alone can hide bursts.

## Complex bins

- `bin` is a Float index from 0 to half the internal FFT length (N × oversampling / 2). `frequency` and `resolution` use Hz. `hop` is a duration in ms. `channel` is 0 or 1.
- `real`, `imag` and `magnitude` are one-sided input coefficients normalized to peak amplitude. A centered unit sine has magnitude 1. For the opposite channel use `otherReal`, `otherImag` and `otherMagnitude`. Phase is `atan2(imag, real)`.
- `binMag(bin + 3)`, `binReal(bin)`, `binImag(bin)` and their `otherBinMag`, `otherBinReal`, `otherBinImag` variants read the immutable input at an **absolute** index. Fractional indices interpolate and endpoints clamp.

## Mask and phase

- Assign a linear `mask` once to preserve phase for positive gains. For complex processing assign `realOut` and `imagOut` once each. Imaginary outputs at DC and Nyquist are discarded. The engine reconstructs the conjugate bins.
- `state` stores up to 64 scalars per bin. Time-domain buffers, oscillators and sample taps require a sample processor. Pure functions, unit rules and finite-state checks apply to both modes.

Measure a known tone with `mud render FILE --align --signal sine --freq 6000 --out tone.wav`, then `mud spectrum tone.wav --hz 6000`. One impulse cannot characterize a level-dependent mask.

## Bin helpers

```mud
fn linked(k: Float) -> Float {
    return max(binMag(k), otherBinMag(k));
}
```

Use `linked(bin - 2)` inside the spectral block to read the larger stereo magnitude two bins down. In a spectral plugin, functions can see all immutable bin inputs, including the current index, channel and opposite spectrum. Calls stay in the bin loop even if you pass constants. Arguments and local variables can shadow those inputs. Pass parameters and state values explicitly. Functions cannot write per-bin state.
