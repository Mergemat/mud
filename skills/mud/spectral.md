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

Each call owns its FFT and per-bin state. Its output selects either live filters or inverse FFT synthesis. A named stage takes one Float and can read plugin parameters. Use it from process or a helper. MUD aligns dry and wet signal paths and reports total latency. For independent rate, window and overlap menus see [Hop and latency](spectral.md#hop-and-latency). See `mud inspect FILE --fields spectral_stages,latency_samples`.

## Zero latency resonance suppression

Use `bellGain` when the FFT should steer minimum-phase filters on live audio. This stereo detector follows a loud partial near 110 Hz.

```mud
plugin Tame "Tme2" {
    spectral 4096 overlap 8 {
        let loud = max(magnitude, otherMagnitude) > 0.12;
        let low = abs(peakHz - 110Hz) < 6Hz;
        bellHz = peakHz;
        bellQ = 28;
        bellGain = select(loud && low, -18dB, 0dB);
    }
}
```

Each bin proposes a bell. Use `0dB` to skip it. The engine merges centres within half a bin, keeps the 24 largest absolute gains per channel and ramps changes over one hop. `bellHz` defaults to `frequency` and `bellQ` to 4. Raise Q for a narrower cut. Linked detection uses the same controls in both channels. The detector weights the recent part of its window more heavily for faster attack. This broadens the peak compared with the symmetric reconstruction window.

The first sample passes immediately. The detector needs history to identify a tone, so its onset can pass before the cut settles. Test the attack and sustained level separately. For phase edits, freeze or arbitrary per-bin gains use resynthesis.

## FFT example

Use one `spectral N` block in place of `process` for analysis, per-bin computation and resynthesis. Choose a power of two from 64 through 8192. A complete example follows.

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

For live monitoring, choose the smallest fixed window that separates the tones you need. At 48 kHz a mask or complex stage without oversampling adds half a window of delay. A bell stage adds zero samples at every window size.

| N | Resynthesis delay | Bin spacing |
| ---: | ---: | ---: |
| 64 | 0.67 ms | 750 Hz |
| 256 | 2.67 ms | 187.5 Hz |
| 512 | 5.33 ms | 93.75 Hz |
| 2048 | 21.33 ms | 23.44 Hz |
| 4096 | 42.67 ms | 11.72 Hz |

Test two close tones at the bottom of the control range. Increasing overlap updates a detector more often at the same latency.

MUD scales N and the hop together by 2 above 50 kHz and by 4 above 100 kHz. At 48, 96 and 192 kHz the same stage has the same bin spacing and hop duration. Oversampling multiplies the internal rate and transform length together. MUD limits the host multiplier for the entire graph if any combination of window and oversampling would exceed 65536 points. Use `fftSize`, `hopSamples` and `resolution` for the active grid.

```mud
plugin Detail "Dta7" {
    param rate: Choice = Eco { Eco=1, Fine=2, High=4 };
    param size: Choice = Live { Live=512, Long=2048 };
    param step: Choice = Low { Low=4, High=8 };
    oversample rate offline 4;
    spectral size offline 2048 overlap step offline 8 { mask = 1; }
}
```

Use a second Choice instead of any offline number for a bounce menu. Its values must exist in the live menu. Omit offline to follow playback. Same options on named stages. A resynthesis window menu reserves half its longest scaled window even when a smaller option is selected. MUD aligns branches and adds the resampling delay once. `mud inspect FILE --fields spectral_stages,timing,latency_samples` gives the nominal values at 48 kHz. Use the actual `latency_samples` from a render at the session rate. Render with `--offline --align` for a compensated bounce.

## Callback timing

Stages with a maximum window of 2048 or larger split analysis, bin operations and any inverse FFT across samples by default. Controls and input still refer to the hop boundary. The same scheduling is available on smaller windows with `spread`. For live filters, scheduling affects detector reaction time only.

Run `mud bench FILE --rate 192000 --block 64 --automate --iterations 30000` on a high-rate target. Compare `p999_budget_pct`, `max_budget_pct` and `deadline_misses`. A 64-frame callback at 192 kHz leaves 333 µs for the entire graph.

## Complex bins

- `bin` is a Float index from 0 to `fftSize / 2`. `frequency` and `resolution` use Hz. `hop` is a duration in ms. `channel` is 0 or 1.
- `real`, `imag` and `magnitude` are one-sided input coefficients normalized to peak amplitude. An isolated bin-centered unit sine reads close to 1. Near DC or Nyquist the mirrored lobe can affect the reading. For the opposite channel use `otherReal`, `otherImag` and `otherMagnitude`. Phase is `atan2(imag, real)`.
- `binMag(bin + 3)`, `binReal(bin)`, `binImag(bin)` and their `otherBinMag`, `otherBinReal`, `otherBinImag` variants read the immutable input at an **absolute** index. Fractional indices interpolate and endpoints clamp.

## Peak tracking and phase propagation

- `peakBin` locates the strongest local peak within two bins, interpolated across the analysis window’s main lobe. `peakHz` gives its frequency. Both channels share the same anchor. A bin with no nearby peak keeps its own index.
- `phaseAdvance` measures the phase change in radians since the last hop in this channel, unwrapped around the bin frequency. `phaseHz` converts it to Hz. The first frame and silent bins use the expected advance. Gate estimates by magnitude in noisy regions.
- For a freeze, capture the magnitude, `atan2(imag, real)` and `phaseAdvance` while the signal is present. During the hold, advance the saved angle by the saved step each hop and wrap with `tau * fract(angle / tau)`. Write the magnitude times cosine and sine to the complex outputs. Check for pitch drift after the source stops.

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
