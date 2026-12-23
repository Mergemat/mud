# MUD spectral

## Stereo spectral processing

One call to a named stage owns one stereo transform and its history. MUD collects samples each frame, captures controls once per hop, transforms both channels together and visits every bin from DC through Nyquist. A mask or complex output also runs an inverse transform.

In an empty folder, save this program as `Sound.mud`. The stage below applies the same control to every bin. It makes timing and alignment easy to check before adding your own processing.

```mud
plugin Probe "Prb1" {
    param amount: Float = 0.7 in 0..1 smooth 15ms;
    spectral scale 2048 overlap 4 {
        mask = amount;
    }
    process {
        let wet = input |> scale;
        observe difference = input - wet;
        output = wet;
    }
}
```

```sh
mud explain Sound.mud --symbol scale
mud render Sound.mud --signal sine --set amount=1 --tap difference --align --out out/difference.wav
mud analyze out/difference.wav --fields peak
```

At 48 kHz expect a 2048-point FFT every 512 frames, 1024 frames of reported latency and a difference near floating-point noise. MUD aligns the dry path for subtraction. Reusing `wet` gives the observation and output the same history. Another `input |> scale` call would add a second FFT stream.

- **Controls.** A hop lasts `hopSamples / samplerate`. Use `hop` for its duration in ms. Changing overlap from 4 to 8 halves the update interval and doubles the transform count at the same window size. Restricting a mask to a narrow band still visits every bin.
- **State.** Declare per-bin state inside the named stage. Plugin-level state belongs to `process`. Each channel has its own history. Both arms of `select` run. Expressions that depend only on controls and `hop` can run once per hop. Use `mud explain Sound.mud` to see where they run.
- **Stereo.** `magnitude` and `otherMagnitude` read the same bin on opposite channels. A symmetric mask can share its calculation across the pair. Check `workload.stages.linked_mask` and the reason in `mud explain`. Verify the intended level and phase relationship on unequal channels.
- **Verification.** Test material the processor should change and a clean recording it should preserve. Compare at equal target reduction and inspect the removed signal. Check the attack and the sustained section separately. Use `mud bench Sound.mud --matrix --automate` to measure callback deadlines.

## Stages

`x |> f(a) |> g` means `g(f(x, a))`. Pipes pass the expression on the left as the first argument. Arithmetic binds first. For serial processing, `let wet = input |> scale |> tanh;` applies saturation after the FFT stage. For parallel consumers reuse the same binding.

A named stage takes one Float and can read plugin parameters. Call it from `process` or a helper. Each call owns its FFT and per-bin state. MUD aligns dry and wet paths and reports total latency. Use `mud inspect Sound.mud --fields spectral_stages,latency_samples`. For independent rate, window and overlap menus see [Hop and latency](spectral.md#hop-and-latency).

## Zero latency resonance suppression

Assign `bellGain` when analysis should control minimum-phase filters on live audio. Each bin proposes a bell. A gain of `0dB` skips the bin. `bellHz` defaults to `frequency` and `bellQ` defaults to 4. The engine merges centers within half a bin, keeps the 24 largest absolute gains per channel and ramps changes over one hop.

The first sample passes immediately. The detector still needs history, so the onset can pass before a gain change settles. The analysis window weights recent samples more heavily, broadening the peak compared with the symmetric reconstruction window. For phase edits or arbitrary per-bin gains use resynthesis.

## FFT example

For a processor with no sample path, use one `spectral N` block in place of `process`. Choose a power of two from 64 through 8192. This identity check exercises the forward transform, complex output and inverse transform.

```mud
plugin Identity "Wwin" {
    spectral 2048 {
        realOut = real;
        imagOut = imag;
    }
}
```

## Hop and latency

The FFT hop is the number of frames between transforms. Divide the active FFT size by the overlap to get the hop in internal frames. For live monitoring, choose the smallest fixed window that separates the tones you need. At 48 kHz a mask or complex stage without oversampling adds half a window of delay. A bell stage adds zero samples at every window size.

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

For the gain stage in `mud search --docs "Stereo spectral processing"`, run `mud explain Sound.mud --symbol scale` to see where the stage executes and why MUD shares its mask or evaluates it separately. Use `--symbol scale.mask` to focus on a binding. A schedule shows what runs and how often. Use `mud bench Sound.mud --matrix --automate` for measured timing at 16, 32, 64 and 128 frames from 44.1 to 192 kHz. Repeat without automation for steady settings.

Stages with a maximum window of 2048 or larger split analysis, bin operations and any inverse FFT across samples by default. MUD captures input and controls at the hop boundary. In `workload.stages`, `work_slots` counts steps per hop and `slot_spacing_samples` is the distance between them at the internal sample rate. The same scheduling is available on smaller windows with `spread`. For live filters, scheduling affects detector reaction time only.

Check each target rate before committing to a design. For example, `spectral 2048 overlap 4` at 192 kHz and 1× uses an 8192-point FFT every 2048 host frames. That gives 93.75 hops per second and 4097 bins per channel per hop. Doubling overlap doubles the visits. Raising oversampling increases the number of bins while keeping the same frequency spacing within the expansion limit. Narrowing the focus band changes the mask and leaves the loop length intact.

```sh
mud inspect Sound.mud --rate 192000 --block 64 --fields workload
mud bench Sound.mud --rate 192000 --block 64 --iterations 30000
mud bench Sound.mud --rate 192000 --block 64 --iterations 30000 --automate
```

Repeat with the heaviest live choices set explicitly. During a quality change MUD can run two paths while priming and crossfading. Compare `mud inspect Sound.mud --rate 192000 --block 64 --offline --fields workload` at the same rate for a bounce. Workload counts describe one steady path. Only a timed run gives CPU cost. Compare `p999_budget_pct`, `max_budget_pct` and `deadline_misses`. A 64-frame callback at 192 kHz leaves 333 µs for the entire graph.

On macOS the default real-time test counts wakeup delay in `deadline_misses`. Check `kernel_deadline_misses` for processing alone and `cpu_deadline_misses` for thread CPU time. Add `--unpaced` to stress-test consecutive callbacks. Keep both results when reporting a timing problem.

## Complex bins

- `bin` is a Float index from 0 to `fftSize / 2`. `frequency` and `resolution` use Hz. `hop` is a duration in ms. `channel` is 0 or 1.
- `real`, `imag` and `magnitude` are one-sided input coefficients normalized to peak amplitude. An isolated bin-centered unit sine reads close to 1. Near DC or Nyquist the mirrored lobe can affect the reading. For the opposite channel use `otherReal`, `otherImag` and `otherMagnitude`. Phase is `atan2(imag, real)`.
- `binMag(bin + 3)`, `binReal(bin)`, `binImag(bin)` and their `otherBinMag`, `otherBinReal`, `otherBinImag` variants read the immutable input at an **absolute** index. Fractional indices interpolate and endpoints clamp.

## Peak tracking and phase propagation

- `peakBin` locates the strongest local peak within two bins, interpolated across the analysis window’s main lobe. `peakHz` gives its frequency. Both channels share the same anchor. A bin with no nearby peak keeps its own index.
- `phaseAdvance` measures the phase change in radians since the last hop in this channel, unwrapped around the bin frequency. `phaseHz` converts it to Hz. The first frame and silent bins use the expected advance. Gate estimates by magnitude in noisy regions.
- Use `atan2(imag, real)` for the current angle in radians. `phaseAdvance` is the change over one hop. Check phase and pitch on a sustained test tone at multiple host rates.

## Mask and phase

- Assign a linear `mask` once to preserve phase for positive gains. For complex processing assign `realOut` and `imagOut` once each. Imaginary outputs at DC and Nyquist are discarded. The engine reconstructs the conjugate bins.
- `state` stores up to 64 scalars per bin. Time-domain buffers, oscillators and sample taps require a sample processor. Pure functions, unit rules and finite-state checks apply to both modes.

Measure a known tone with `mud render FILE --align --signal sine --freq 6000 --out tone.wav`, then `mud analyze spectrum tone.wav --hz 6000`. One impulse cannot characterize a level-dependent mask.

## Bin helpers

```mud
fn linked(k: Float) -> Float {
    return max(binMag(k), otherBinMag(k));
}
```

Use `linked(bin - 2)` inside the spectral block to read the larger stereo magnitude two bins down. In a spectral plugin, functions can see all immutable bin inputs, including the current index, channel and opposite spectrum. Calls stay in the bin loop even if you pass constants. Arguments and local variables can shadow those inputs. Pass parameters and state values explicitly. Functions cannot write per-bin state.
