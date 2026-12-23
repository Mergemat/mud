# MUD

MUD compiles a processor and its editor from local source. The same entry drives offline rendering, measurement, web playback and native builds. A standalone `measure` file runs offline against recordings or a compiled processor.

Use only MUD for audio generation, processing, analysis and verification. No Python or external audio tools.

`mud commands` lists operations. `mud describe COMMAND` gives the usage, an example and the result schema. `mud search --docs TOPIC` opens one reference section. All three work offline.

## Execution model

One project has a plugin entry, normally `Sound.mud`. Its header supplies the public name and four-character product code. The manifest `mud.toml` sits beside it. A `view` declaration selects an editor. Without one the processor has a numeric inspector. The processor can run with no editor open.

| Scope | Lifetime and work |
| --- | --- |
| `plugin` | Declares parameters, assets, functions, state, routing and execution options. The host creates an independent processor per instance. |
| `process` | Consumes one sample per channel per internal frame. Reads the original input pair. State and delay memory persist across callbacks. |
| `spectral` | Collects a stereo stream, takes control values at each hop and processes the bins of both channels. State belongs to a bin and channel. |
| `analysis` | Makes signal measurements and named observations available to the editor. The display can refresh independently of processing. |
| `measure` | An offline program with audio, numbers and series. Each call to `render` starts a new processor. |

A host frame contains all channels at one instant. A block contains several frames. `--rate` and `--block` refer to the host. Oversampling multiplies the number of internal frames. The time available to finish a callback is still block size divided by host rate.

## Project files and identity

```sh
mud init Orbit
cd Orbit
mud check Sound.mud
mud inspect Sound.mud --fields name,code,kind,vendor,plugin_version,params.id,params.default
mud explain Sound.mud --rate 48000 --block 64
```

`mud init` in the current folder reuses an existing entry and leaves existing files intact. Where there are several entries, `mud init --name Orbit` selects `Orbit.mud`. `mud new Orbit.mud` creates one source file. `mud new View.mudx` supplies an editable view. `mud check A.mud B.mud` checks the entries together for conflicting product codes.

| Manifest `kind` or `init --kind` | Main bus | Event and host behavior |
| --- | --- | --- |
| `effect` (default) | In and out | Can request a sidechain or MIDI. A MIDI-controlled audio effect uses AU type aumf. |
| `analyzer` | In and out | Can pass audio through while publishing measurements. |
| `instrument` | Output only | Reads MIDI explicitly. AU type aumu. |
| `generator` | Output only | Runs freely without MIDI. AU type augn. |

```toml
vendor = "My Studio"
version = "1.2.3"
kind = "effect"
presets = "bank.json"
```

`version` is the plugin version, default `0.1.0`. Use three numeric components up to `65535.255.255`. The vendor accepts 1–63 ASCII characters including a letter or digit. Add the optional bank beside the manifest. For the gain starter a valid `bank.json` is

```json
[
  {"name":"Quiet","set":{"amount":0.25}},
  {"name":"Half","set":{"amount":0.5}}
]
```

Preset values use physical units. Unspecified parameters return to their defaults. The host lists Default first. The editor actions `presetMenu`, `presetPrev` and `presetNext` use the same bank. Native session state also stores A/B and the undo history for the instance.

The plugin code has four alphanumeric characters and begins with an uppercase letter. It determines the AU subtype, VST3 class and bundle ID. Codes that differ only by case conflict. Keep a released code with the processor through renames. Generate a new one for a different product. Output filenames follow the plugin name.

## Signal flow

The gain project accepts `amount` from 0 through 1. This round makes a repeatable input, changes the gain at one second, then measures both sides of the change.

```sh
mud render generate sine --freq 1000 --amp 0.5 --rate 48000 --seconds 2 --out out/in.wav
mud render Sound.mud --input out/in.wav --set amount=1 --at 1:amount=0.5 --align --out out/wet.wav
mud analyze compare out/in.wav out/wet.wav --window 0.25..0.75,1.25..1.75 --fields windows.gain_db
```

Expect 0 and about −6.02 dB. The initial value applies at the first frame. Subsequent moves use the parameter's smoothing interval. Both measurements avoid the transition. For a continuous view of the transition use `mud analyze out/wet.wav --at 0.98,1,1.02 --plot out/levels.png`.

A standalone signal path with a stateful filter, a dry branch and a tap follows. Save as `Split.mud` in an empty directory.

```mud
plugin Split "Spl8" {
    param cutoff "Cutoff": Hz = 1200Hz in 80Hz..18000Hz log smooth 8ms;
    param mix "Mix": Float = 1 in 0..1 smooth 10ms;
    process {
        let low = input |> lowpass(cutoff, 0.707);
        observe removed = input - low;
        output = lerp(input, low, mix);
    }
    analysis {
        level = peak(output);
    }
}
```

```sh
mud check Split.mud
mud render Split.mud --signal noise --tap removed --out out/removed.wav
mud analyze response Split.mud --hz 100,1200,8000 --plot out/filter.png
```

At full mix `removed` is the difference between input and output. It remains available when Mix is zero. A tap replaces the normal output in that render. A tap on a branch measures the branch at its point in the graph, independent of later mix controls.

## Values, controls and clocks

`Float` is unitless. `Bool` holds a condition. `Hz`, `ms` and `dB` carry units. Write `1.5`, `true`, `440Hz`, `10ms`, `1s` and `-3dB`. Seconds convert to ms. Ranges include both endpoints. CLI control values omit the suffix and use the parameter's physical units.

| Expression | Result |
| --- | --- |
| `gain(-6dB)` | Linear amplitude ratio, about 0.5012 |
| `440Hz / samplerate` | Cycles per internal frame |
| `1 / 440Hz` | One period in ms |
| `440Hz * 10ms` | 4.4 cycles |
| `cutoff / 1Hz` | The numeric frequency |
| `select(channel == 0, input, other)` | Left input on either channel in stereo |
| `a - b \|> abs` | Absolute value of the difference |

Add, subtract and compare like units. Multiply by a Float to scale. Divide like units to get a Float. The pipe passes the left expression as the first argument. `input |> lowpass(1200Hz, 0.707) |> tanh` expands to `tanh(lowpass(input, 1200Hz, 0.707))`.

A parameter declaration has an ID, optional display label, type, default and domain. Host automation, saved values, UI bindings and CLI settings address the ID. Use a label to change the displayed name. Preserve the published domain and mapping.

- `param timeL "Time L": ms = 200ms in 1ms..500ms smooth 12ms;` interpolates changes linearly. The first block starts at the initial setting.
- `param cutoff: Hz = 1000Hz in 20Hz..20000Hz log smooth 5ms version 2;` maps host control positions logarithmically. The introduction version defaults to 1. Give newly added parameters a higher version than existing ones.
- `param shift: Float = 0 in -12..12 step 1;` places the endpoints and default on a discrete grid.
- `param mode "Mode": Choice = Stereo { Mono=0, Stereo=1 };` defines 2–64 ascending numeric choices with a named default. DSP reads the number. Both `--set mode=Mono` and `--set mode=0` select Mono.

`samplerate` follows internal processing. `bpm` is quarter notes per minute. `beat` is the duration of one quarter note in ms. Without a host tempo they read 120 and 500 ms. `hasTempo` distinguishes the fallback. A dotted eighth lasts `beat * 0.75`. An eighth-note triplet lasts `beat / 3`.

Position values `ppq`, `barStart`, `loopStart` and `loopEnd` count quarter notes. Check `hasPosition`, `playing` and `looping` before deriving phase from transport. `meterTop` and `meterBottom` give the time signature. Offline playback starts at zero in 4/4. Hosts update transport per block. A reproducible timeline can include a seek, a new bar origin and a stop.

```sh
mud render Sound.mud --bpm 96 --seconds 4 --at 0:@meter=7/8 --at 0:@ppq=7 --at 0:@barStart=7 --at 1:@loop=7..10.5 --at 2:@loop=off --at 3:@playing=false --out out/clock.wav
```

## State, functions and delay lines

`let` holds a local value. `let mut` permits reassignment in the current frame. `state` persists across frames. Reading after an assignment yields the new value. On reset MUD restores initial state, clears delay memory and restarts oscillators. Both branches of `select` evaluate. Guard a denominator or logarithm at the operation itself.

A function owns private state and buffers at each call site, independently for each channel. This processor subtracts a low-passed return from the input to make a comb. At a fixed 10 ms the teeth are 100 Hz apart. Change `lag` to move them. An impulse shows the first negative return.

```mud
plugin Teeth "Tth3" {
    param lag: ms = 10ms in 1ms..40ms smooth 20ms;
    fn delayed(x: Float, age: ms) -> Float {
        buffer memory = 40ms;
        let prior = read(memory, age);
        write(memory, x);
        return prior;
    }
    process {
        observe echo = input |> delayed(lag) |> lowpass(6000Hz, 0.707);
        output = (input - echo) * 0.5;
    }
}
```

A read age clamps to one sample through the declared length. Fractional ages interpolate linearly. One sample selects the most recent write. Read the taps before the single advancing write. For feedback, include the desired fraction of the previous return in the value being written. Each channel has independent memory. Fixed oversampling is required. The total of expanded line durations times the oversampling factor is limited to 120 seconds per channel.

`tail 3s;` tells a host how long sound can persist after input ends. `latency 240;` declares an existing delay of 240 **host samples** for compensation, bypass and alignment. At 1× a lookahead path can read `240 / samplerate` before writing. An explicit declaration applies to every bus. Align parallel paths in the DSP.

Split source with `include "dsp/Teeth.mud";` inside the plugin. An include contributes declarations in the same scope. Keep it under the project directory and omit the plugin wrapper. Pass parameter values to typed functions. Put a buffer inside the function that uses it. Check the entry to compile the whole graph.

## Sample operations and assets

| Operation | Units and history |
| --- | --- |
| `lowpass(x, f, q)`, `highpass`, `bandpass` | Two-pole filters. Frequency in Hz, Q from 0.05 to 100. Bandpass has unity gain at center. |
| `envelope(x, 5ms, 80ms)` | Tracks absolute peaks with independent attack and release times. |
| `compressorGain(x, -18dB, 4, 5ms, 80ms)` | Linear gain for a hard-knee peak compressor. Multiply the program signal by this result. The detector argument can be a separate key. |
| `phasor(440Hz)` | Phase in [0, 1). `sin(tau * phasor(440Hz))` generates a sine. Each call site has its own phase. |
| `saw(f)`, `square(f)` | Band-limited edge correction. Silent at zero and at or above Nyquist. |
| `pitchHz(x, 65Hz, 900Hz)` | Monophonic estimate. Read `pitchConfidence()` after the call. The last frequency persists as confidence falls. Supported bounds lie within 65–1500 Hz. |

An impulse declaration `impulse room "Room.wav";` creates a callable filter `room(input)`. MUD embeds the WAV and prepares it at the active rate. A direct head and partitioned FFT tail add zero latency. Mono filters both channels alike. Stereo filters each side separately. Use fixed 1× processing. Assets and active calls each have a two-second total budget, with up to eight calls.

`model tube "weights.json";` creates a function such as `tube(input)`. Supply features in training order. Each call has independent recurrent state per channel. Version 1 supports 1–16 inputs and 1–16 layers up to width 64 with scalar output. Layer types are `linear`, `tanh`, `relu`, `sigmoid`, `gru` and `lstm`. A rate or oversampling change changes the speed of recurrence. Inspect `models` and `workload` at the target rate.

## Signal buses and MIDI

`input` and `other` are the current and opposite original samples. `channel` is 0 for left and 1 for right. In mono both samples are equal. Independent-channel effects can also support matching quad, 5.1, 7.1 and 7.1.4 layouts. Opposite-channel access, channel selection, samples, MIDI, stereo IRs, stems or external inputs restrict the main bus to mono or stereo.

`sidechain` and `otherSidechain` read the first auxiliary pair. `sidechain(2)` reads the second key. The largest literal index from 1 to 4 determines the input count. A disabled bus supplies zeros. A mono key feeds both sides. Repeat `--sidechain` in bus order at the main WAV rate. A short key is zero-padded.

`stem clean = input;` in `process` creates a named tap and optional native output bus. The host can enable up to eight in declaration order. Each uses the main layout. Multiple keys and stems require fixed 1× processing. All outputs must have the same spectral latency.

`mud init Keys --kind instrument` creates a playable MIDI entry. In its directory try

```sh
mud render Sound.mud --signal silence --seconds 2 --at 0:@note60=100 --at 0.25:@note64/2=80 --at 0.5:@bend/2=4096 --at 0.75:@note60=0 --at 1:@note64/2=0 --out out/notes.wav
```

The bend event is available to a voice that reads `midiBend`. The starter plays the two pitches with its own oscillator code. `/2` selects channel 2. Without a suffix events use channel 1.

| Event after `--at SECONDS:` | DSP access |
| --- | --- |
| `@note60=110`, `@note60=0` | Press and release. `midiNote(60)` gives the highest held velocity for that key across channels, scaled to 0–1. |
| `@cc64=127`, `@cc64=0` | Sustain on and off. Sustain, note-off and CC 120/123 act on the sending channel. `midiCC(64)` returns the latest scaled value. |
| `@bend/2=-4096` | Signed input from −8192 to 8191. `midiBend(i)` ranges from −1 to just below 1. Multiply by the controller's semitone range. |
| `@pressure/2=90`, `@poly60/2=90`, `@cc74/2=90` | `midiPressure(i)`, `midiPolyPressure(i)`, `midiSlide(i)`. CLI values use 0–127 and DSP reads 0–1. |

Voice slots are zero-based. Each belongs to a channel and key. `midiChannel(i)` returns a channel from 1 to 16. `midiVelocity(i)` goes to zero on release and `midiKey(i)` keeps the pitch for the tail. Repeated identical key and velocity values do not encode a new attack by themselves. On overflow the oldest slot gives way. A released slot can resume a stolen note that is still held.

A literal loop expands before type checking. The highest referenced slot determines voice count. Indices can be literals or loop counters. State, buffers and stateful calls inside the expanded loop have distinct histories. This voice bank uses a separate oscillator and attack/release envelope for each slot. Save in an instrument project.

```mud
plugin Bank "Bnk8" {
    state amp[8] = 0;
    process {
        let mut total = 0;
        for i in 0..8 {
            let key = midiKey(i) + 2 * midiBend(i);
            let hz = 440Hz * exp2((key - 69) / 12);
            let v = midiVelocity(i);
            let t = select(v > amp[i], 4ms, 120ms);
            amp[i] = lerp(amp[i], v, 1 - exp(-1 / (samplerate * t)));
            total = total + amp[i] * sin(tau * phasor(hz));
        }
        output = total * 0.1;
    }
}
```

`sendNote(1, midiKey(0)+12, midiVelocity(0));` owns a gate. A positive velocity opens it. Zero closes it. Changing channel or pitch releases the previous note. `sendCC(1, 74, midiSlide(0));` emits changes. Output statements read the left channel once per host frame. `--midi-out notes.mid` saves outgoing events on the input timeline even with audio alignment. A native host must support MIDI output. Web playback has no external MIDI buses.

## Sample playback

The main input and the editor's sample slot are independent. `mud render Sound.mud --sample keys.wav --signal silence --at 0:@note60=100 --at 1:@note60=0 --out out/key.wav` feeds the sample reader while leaving the main bus silent.

- `sampleDuration()` returns ms. `sampleAt(position)` reads at a position in ms, estimates speed per call site and returns zero outside the clip. For loops, seeks or grains, `sampleAt(position, speed)` takes an explicit signed ratio. The position controls the cursor. A ratio of −1 describes reverse playback at source speed.
- `sample = "Keys.wav"` in `mud.toml` embeds a default up to 524288 frames. Clearing a user sample restores it. Native editors can load WAV and AIFF at 8–192 kHz. Long user clips stream with read-ahead. Offline processing waits for full resolution. A session stores the absolute user path.
- `samples = [{root = 36, file = "low.wav"}, {root = 72, file = "high.wav"}]` embeds a keyboard map. Use 1–128 distinct MIDI roots with at most 524288 frames per zone and 2097152 overall. This bank is independent of the editor slot.
- `sampleVoice(key, elapsed)` selects the nearest root, preferring the lower one at a tie. It transposes from elapsed ms since the strike. For a moving pitch integrate the playback position and use `sampleAt(position, speed, key)`. `sampleRoot(key)` and `sampleDuration(key)` describe the selected source.

## Spectral execution

A top-level `spectral N` can replace `process`. A named stage takes a Float stream from `process` or a helper and returns a Float stream. One call owns one stereo transform. Bind a result once for parallel consumers. Each hop captures the controls, transforms both channels and visits DC through Nyquist. MUD aligns branches that meet again.

```mud
plugin Rebuild "Rbl4" {
    spectral 2048 overlap 4 {
        realOut = real;
        imagOut = imag;
    }
}
```

`mask = 1;` also reconstructs the input. A mask is linear gain. Complex output requires both components. The engine discards imaginary values at DC and Nyquist and reconstructs conjugate bins. `bellGain` instead controls minimum-phase filters on the live path. Each bin proposes a bell with default center `frequency` and `bellQ` of 4. Zero dB skips the bin. Centers within half a bin merge. Up to 24 bells per channel ramp over a hop. This path adds no resynthesis latency.

| In the bin loop | Meaning |
| --- | --- |
| `fftSize`, `hopSamples`, `hop` | Active transform length, frames per step and time per step in ms |
| `bin`, `frequency`, `resolution` | Index 0 through N/2, center frequency and bin spacing in Hz |
| `real`, `imag`, `magnitude` | One-sided input normalized to peak amplitude. Opposite values use `otherReal`, `otherImag` and `otherMagnitude`. |
| `binMag(k)`, `binReal(k)`, `binImag(k)` | Immutable input at absolute index k. Fractional indices interpolate. Endpoints clamp. For a neighbor use `bin + 1`. |
| `peakBin`, `peakHz` | Interpolated local peak within two bins, shared across the pair. Without a nearby peak the current bin remains the anchor. |
| `phaseAdvance`, `phaseHz` | Unwrapped change since the last hop in radians and its frequency. First and silent frames use expected advance. `atan2(imag, real)` gives the current phase. |

Per-bin state persists between hops. Use `1 - exp(-(hop / 30ms))` for a 30 ms smoothing coefficient at the active hop. A symmetric expression over both channels can share a mask. `mud explain Sound.mud` reports the decision and its reason. For live timing use the selected workload at the session rate.

## Window size and processing rate

Base windows are powers of two from 64 through 8192. At 48 kHz and 1×, a fixed resynthesis stage delays audio by half a window. Divide the active size by overlap for the hop. The following values use overlap 4.

| Window | Hop | Resynthesis latency | Bin spacing |
| ---: | ---: | ---: | ---: |
| 256 | 64 frames | 2.67 ms | 187.50 Hz |
| 512 | 128 frames | 5.33 ms | 93.75 Hz |
| 2048 | 512 frames | 21.33 ms | 23.44 Hz |
| 4096 | 1024 frames | 42.67 ms | 11.72 Hz |

MUD scales the window and hop by 2 above 50 kHz and 4 above 100 kHz. Oversampling scales internal rate and transform length together. The graph limits host scaling when a combination would exceed 65536 points. Read the active values from the workload. At 192 kHz, base 2048 and overlap 4 normally mean an 8192-point FFT every 2048 host frames. Overlap 8 doubles the transforms per second at the same spacing.

`oversample 4;` fixes the factor. Available factors are 1, 2, 4, 8, 16 and 32. A Choice can control processing quality. The following example selects live rates and windows independently and uses fixed bounce settings.

```mud
plugin Quality "Qlt3" {
    param quality: Choice = Eco { Eco=1, High=2 };
    param size: Choice = Short { Short=512, Long=2048 };
    oversample quality offline 2;
    spectral size offline 2048 overlap 4 { mask = 1; }
}
```

A window menu reserves latency for its longest scaled resynthesis window. The engine adds resampler delay once. During a switch two paths can be active for priming and crossfade. `mud inspect Sound.mud --rate 96000 --block 64 --offline --fields workload` shows a steady bounce schedule. `mud render Sound.mud --offline --align --out out/bounce.wav` executes that path and compensates the reported latency. Live settings apply to both paths when there is no offline override.

## Render inputs and time

`mud render FILE` writes stereo float32. `mud render generate SOURCE` writes a stimulus alone. A generated source accepts `--rate`, `--freq` in Hz, `--amp` as linear peak and `--seed`. For `render` the defaults include 48 kHz, 128 frames per block, two seconds of generated material, 1000 Hz, amplitude 0.5 and seed 1. A WAV keeps its rate and defaults to its full duration.

| Option | Semantics |
| --- | --- |
| `--signal sine`, `square`, `two-tone`, `sweep` | Tonal sources for level, nonlinear and frequency tests |
| `--signal demo`, `noise`, `stereo-noise`, `pink` | Program material or noise. Stereo noise drives the channels independently. |
| `--signal impulse`, `silence` | An isolated arrival or a zero input for releases and instruments |
| `--offset S --seconds D` | Begin at S seconds of the source and process D seconds. The processor starts fresh. |
| `--set id=value`, `--at S:id=value` | Initial physical value and a timed edit. Repeat for several parameters or events. |
| `--tap NAME` | Record an observation or stem in place of the main output. |
| `--tail S`, `--trim-tail -90` | Extend with S seconds of silence. Trim only the extension after the last sample over the dBFS threshold plus up to 250 ms. Check `tail.guard_clipped`. |
| `--align` | Compensate the processor's declared latency. Keep a raw render to measure absolute arrival. |

For stateful processing, rendering a source interval, measuring a window of an existing render and running a processor on a selected analysis window are different operations. A render from time zero retains the entire lead-in. A later slice of its WAV retains that audible history. `analyze --plugin` starts with fresh state in each requested window.

## Audio quality

A sound quality review can start from the plugin or an existing pair. `mud render audition` defaults to a ten-second demo. With `--input` it processes the recording. The destination must be new or empty. Audition already compensates declared latency.

```sh
mud render audition Sound.mud --input take.wav --out out/pass
mud analyze spectrogram out/pass/dry.wav --against out/pass/wet.wav --channel stereo --diff --plot out/pair.png
```

| Output | Contents |
| --- | --- |
| `dry.wav` and `wet.wav` | Aligned original levels. Use these for headroom, gain, cancellation and residuals. |
| `matched.wav` | Wet audio adjusted for listening when a match is available. The report records the adjustment. |
| `clip.wav` | Dry then matched wet near the largest residual. |
| `levels.png` and `spectrum.png` | Level history, frequency comparison, phase between channels, coherence and mono loss |
| `time.png` and `change.png` | Time-frequency view and change over time, including a B−A map |
| `report.json` | Settings, measurements and output information for the pass |

Listen to the WAV through the client's audio tool at the source rate. To isolate a different interval use `mud render listen out/pass/matched.wav --offset 1 --seconds 2 --out out/clip.wav`. Extract the same interval from dry. Ordinary extraction writes stereo float32. `--preview` writes PCM16 at the original rate and reduces gain only to avoid clipping. Inspect `gain_db`. An explicit `--peak -1` normalizes a listening copy to −1 dBFS. Keep the original for analysis. Never downsample for listening.

## Comparing renders

`mud analyze compare A B` takes aligned WAVs at the same sample rate. A is the reference. Gain is B/A in dB. The raw difference is B−A. `--match` writes an adjusted B for listening. `--difference` writes the phase-sensitive residual. A polarity flip can give a large residual and a dark spectrogram difference at the same time.

```sh
mud analyze compare a.wav b.wav --match out/matched.wav --difference out/residual.wav --plot out/change.png
mud analyze compare a.wav b.wav --window 0.2..0.4,0.8..1 --fields windows.gain_db,windows.0.a.peak_dbfs
mud analyze compare a.wav b.wav --bands 80..250,3000..5000 --window 0.2..0.4,0.8..1 --fields bands.gain_db
```

Windows are half-open in seconds. `compare` keeps them under `windows` even for one interval. Band rows run in band order then window order. Each band uses a passband with four-bin cosine shoulders outside the range and a default FFT length of 4096. Overlapping filters share energy. Filtering the continuous material before measuring a short region limits leakage from cut edges. Band gain is null when either component falls below −120 dBFS RMS.

For polarity and mono checks, mid is (L+R)/2 and side is (L−R)/2. `mud analyze b.wav --fields dynamics.worst_mono` locates the largest loss in consecutive 100 ms intervals above the level gate, including a shorter final interval. A whole-file correlation can conceal a brief cancellation.

## Measurements

`mud analyze take.wav` gives stereo loudness, levels, clipping and dynamics. `peak_dbfs` uses sample peaks. `true_peak_dbtp` uses 4× interpolation below 96 kHz, 2× below 192 kHz and sample peaks at 192 kHz. `lufs` is integrated loudness. Momentary and short-term values use the last complete 400 ms and 3 s intervals. Short or silent material can give null.

```sh
mud analyze take.wav --fields lufs,peak_dbfs,true_peak_dbtp,clipped_samples,correlation
mud analyze take.wav --at 0.5,1.25 --fields points.rms_dbfs,points.correlation
mud analyze take.wav --window 0.1..0.4,0.8..1.1 --fields windows.peak,windows.rms
mud analyze take.wav --expr '(input - other) * 0.5' --fields rms_dbfs
mud analyze wet.wav --against dry.wav --expr 'input - sidechain' --fields peak,rms
```

Supply up to 16 intervals. `analyze` flattens one window into the top level. Several windows return `windows` in request order. `--at` takes times in seconds. A selection resets local time. Use one window per plot. `--channel`, `--expr`, `--plugin`, `--against`, `--freq` and `--bands` select single-channel analysis. A processor still sees both channels. With `--against` the reference supplies `sidechain`. Plain stereo loudness and clipping use the unmodified WAV invocation.

### Processor experiments

```sh
mud analyze response Sound.mud --hz 80,1000,8000 --plot out/response.png
mud analyze probe Sound.mud --hz 100,1000,8000 --db -30,-12,-3 --rate 44100,48000 --fields rows.left.gain_db,rows.thd_db
mud analyze probe Sound.mud --hz 1000 --window 0.003..0.015,0.5..0.58 --plot out/onset.png
mud analyze sweep Sound.mud --input take.wav --signal pink --vary amount=0,0.5,1 --plot out/grid.png --save out/grid.json
```

`response` transforms an impulse response and reports magnitude, phase and group delay. Read the requested and measured frequencies. An impulse characterizes a linear time-invariant path. For a level-dependent path, `probe` fits sine responses at the given frequencies. Input levels are peak dBFS per sine. The default is 250 ms to settle and 250 ms to measure, with latency compensated. Separate tones give left and right gain and phase plus left THD and THD+N. `--together` fits simultaneous tones jointly. Their sum needs headroom.

Probe windows replace warmup and duration. The input runs continuously from onset through all intervals. Each interval needs at least three cycles of the lowest requested tone. Rows follow rate, level, setting, interval, frequency. For harmonic content in an existing WAV use `mud analyze harmonics tone.wav --freq 1000`.

`sweep` resets between conditions. Repeating `--vary` builds a Cartesian product. `--set` fixes another parameter. `--presets bank.json` substitutes a named bank for the grid. Repeated WAV inputs run first at their own rates, then generated signals. `--clips DIR` writes matched pairs in a fresh directory. `001-002.wav` means first input and second setting. `worst_mono.row` indexes report rows from zero.

### Frequency, time and decay

```sh
mud analyze spectrum take.wav --channel stereo --hz 120,440,4000 --fields points.hz,points.dbfs
mud analyze spectrum take.wav --window 0.5..2 --fft 32768 --fields peak_hz,summary.secondary_dbc,tracks.0.persistence
mud analyze spectrogram take.wav --window 0.5..2 --at 0.2,0.8 --hz 440,880 --plot out/time.png --fields edge,points.dbfs
mud analyze decay room.wav --rt60 --fields rt60.left.ms,rt60.right.ms,rt60.broadband.t30_seconds,rt60.broadband.t30_r_squared
mud analyze decay repeats.wav --period-ms 250 --start-ms 240 --plot out/echoes.png
```

`spectrum` measures one channel by default. `--channel stereo` averages powers. One `--hz` query exposes `hz` and `dbfs` directly. Several expose `points`. `--against` gives a per-bin delta where both sides clear the gate. At high coherence, `rl_phase_deg` gives R−L phase. Coherence requires energy in both channels across at least two non-overlapping windows.

`summary.secondary_dbc` compares a second distinct peak with the strongest. A track matches peaks within one bin of its aggregate center. `persistence` is the fraction of windows with a match. `drift_hz` needs two matches. A wide glide can leave the track. Padding a short observation refines the frequency grid without resolving additional tones.

Spectrogram plots use adaptive time and frequency resolution. With `--against` the adaptive image accepts different sample rates up to the lower Nyquist. Specifying `--fft` or `--hop` draws a fixed grid and requires matching rates. `--diff` shows magnitude change, orange for more in B and blue for less. `--band 200..3000 --db=-90..-10` changes the display. Plot times are absolute. Numeric times, including `--at` and `edge`, start at the selected window. In a pair the numeric report measures A. Put wet first to locate its strongest edge.

Numeric cells use a Hann grid, default FFT 1024. `--page 80,10,3,8` selects three rows and eight bins from zero-based row 80 and bin 10. `--plot` enables the sample-domain Edges strip and strongest-edge report. A strong attack can also trigger this detector. Use `--plot out/pair.html` for an interactive plot. Recompute from the WAVs for finer resolution.

`analyze decay --rt60` fits a room impulse response. T20 and T30 extrapolate from shorter slopes. Read the fit quality and verify there is usable decay above the floor. An isolated direct impulse has no fitted slope. For discrete echoes `--period-ms` groups successive returns and `--start-ms` places the first interval.

## Measurement programs

A top-level `measure` block accepts `let`, bounded `for` loops and `report`. Numeric calculations use double precision. Audio retains Float samples. Files and processors come from the command line. A program can read several inputs, generate stimuli and render multiple times with one compiled plugin. For a batch of generated tones see `mud search --docs "Measurement plans"`.

Save this as `Pairs.mud`. It checks common and differential energy on each supplied recording after processing. The gain starter with identical left and right inputs should have zero side RMS. Independent stereo noise should have both components.

```mud
measure {
    for i in 0..inputCount {
        let x = read(i);
        let y = x |> render(64);
        let l = left(y);
        let r = right(y);
        report recording = i;
        report mid = (l + r) * 0.5 |> rms;
        report side = (l - r) * 0.5 |> rms;
    }
}
```

```sh
mud render generate noise --seconds 1 --out out/mono.wav
mud render generate stereo-noise --seconds 1 --out out/stereo.wav
mud check Pairs.mud
mud analyze Pairs.mud --plugin Sound.mud --input out/mono.wav --input out/stereo.wav --fields values --expect values.side.0=0..0.000001
```

`report` appends a scalar or a series in evaluation order. `values.side` holds individual observations. `metrics.side` contains count, mean, min, median, p05, p95, max and max_index. `--expect` uses inclusive bounds on the complete result before field selection. Undefined, missing or out-of-range values fail. A plot can contain up to 16 reports.

### Offline operations

| Signature or expression | Return and constraints |
| --- | --- |
| `read(i)`, `read(i, start, end)` | Audio from zero-based input i, optionally a region in time units. `windows(i, length, hop)` counts complete windows. Hop defaults to length. |
| `sine(440Hz, 1s, 0.25)`, `noise(1s)`, `impulse(1s)`, `sweep(1s)` | Generated audio. `signal(vector, rate)` constructs audio from sample values. |
| `render(x, 64, key)` | Process x in blocks of 64 with an optional key. Starts fresh and compensates declared latency. Set physical values on the command with `--set`. |
| `slice(x, 250ms, 1s)`, `slice(v, 0, 2048, 4)` | Audio interval or every fourth element of a series. End excluded. |
| `samples(x)`, `left(x)`, `right(x)` | Numeric series. `samples` follows `--channel`, default left. `frames(x)` and `rate(x)` give frame count and sample rate. |
| `stats(x)`, `periodic(x, f)` | Time-domain peak, peak frame, RMS, step and third difference, or periodic residual, cycle level range and off-harmonic power at expected output f. |
| `spectrum(x, size)` | One-sided Hz, real, imaginary, phase and magnitude series. Size defaults to input length. Phase is in radians. |
| `band(x, lo, hi, transition)` | Zero-phase band extraction. Leave padding around the measurement interval and slice after filtering. |
| `instantHz(x, lo, hi, transition)` | One phase-based frequency per adjacent sample pair. Isolate one component and exclude quiet regions and filter edges. |
| `partials(x, f, count, width)` | Peaks near multiples of f. Inspect levels before interpreting the peak frequencies. |
| `fit(initial, lower, upper, residual)` | Bounded fit with current parameters in `coeff`. Keep the residual vector length fixed. See `mud search --docs "Model fitting"`. |

Series arithmetic broadcasts a scalar or pairs elements of equal-length series. Comparisons produce 0 or 1. Use `mask`, `diff`, `cumsum`, `rollingMax`, `corr`, `quantile`, `mean`, `median`, `sd` and `rms` on series. `mud lang describe read render slice --context measure` returns the offline signatures.

A buffered clip holds up to 24 million frames. Offline FFT and band operations take 16–1048576 frames. Series and total observations are limited to 4194304 elements. For a long source iterate `for i in 0..windows(0, 1s, 250ms)` and read `read(0, i*250ms, i*250ms + 1s)`. Absolute boundaries round to the nearest frame, ties forward. Continuous processing of a long recording can use `mud analyze take.wav --plugin Detector.mud` without resetting at read boundaries.

## Tests and callback deadlines

`mud test Sound.mud` runs the built-in stress grid and the local `Sound.test.json` suite. `--suite` selects another file. `--case` runs one exact case name. `--replay` isolates an automation run by rate, block size and optional stereo suffix. With `--out` the named case writes its passing output. A grid run writes the highest-peak stress output including latency.

A suite is a JSON array. This example exercises an output tap on the Split processor. Save beside `Split.mud` as `Split.test.json`.

```json
[{
  "name": "removed high band",
  "signal": "sine", "freq": 8000, "rate": 48000, "seconds": 1,
  "tap": "removed", "set": ["cutoff=1200", "mix=0"],
  "expect": {"faults": [0, 0], "latency_samples": [0, 0]},
  "windows": [{
    "start": 0.25, "end": 0.75,
    "bands": [{"hz": [7600, 8400], "gain_db": [-0.5, 0.5]}]
  }]
}]
```

Use `mud test Split.mud --case "removed high band"`. Mix is dry. The tap still carries nearly the whole high tone. `input` can replace `signal` with a WAV under the suite directory. `sample` and `sidechain` name independent files. `at` is an array of timed event strings. `align` compensates latency. Up to 16 windows share one continuous render. Each window has fresh analysis state. Keep `faults` and `latency_samples` at case level.

`gain_db` compares filtered input and output. `outside_db` measures the fraction of output energy beyond a range. Use one per band. The latter uses a Hann FFT over the exact window and needs 16–262144 frames and at least two bins within the range. Silence fails. For stereo tests `mid_rms` measures (L+R)/2 while `side_peak` checks the largest absolute (L−R)/2.

```sh
mud test Sound.mud --out out/stress.wav --fields stress
mud test Sound.mud --replay 48000/31 --out out/replay.wav
mud bench Sound.mud --rate 48000 --block 64 --fields mean_budget_pct,p999_budget_pct,max_budget_pct,deadline_misses
mud bench Sound.mud --rate 48000 --block 64 --automate
```

An over-full-scale warning and a processing fault describe different conditions. Stress audio is float and can exceed unity. Inspect the peak frame, channel, event, stimulus and resulting level. MIDI-enabled benchmarks supply a chord with sustain, expression and retriggers. Key inputs receive separate audio. Check `silent`, `midi_events_per_cycle` and `sidechain_active` when interpreting a low cost.

Budget percentages are relative to one callback deadline. On macOS `deadline_misses` in real-time mode includes wakeup delay. `kernel_deadline_misses` measures elapsed processing and `cpu_deadline_misses` uses thread CPU time. `--unpaced` runs consecutive callbacks and is the default elsewhere. `--matrix` covers 16, 32, 64 and 128 frames across host rates from 44.1 to 192 kHz. The benchmark covers the kernel. Host and editor work have separate costs.

## Editor and delivery

`view "View.mudx";` selects a native scene. The default export returns one Panel with design dimensions. Child bounds use local coordinates. A compact layout has its own `compactWidth` and `compactHeight` and group offsets. This is a complete view for the gain starter.

```mudx
import { Dial } from "mud/ui";

export default function View() {
    return <Panel width={240} height={112}>
        <Dial x={16} y={16} width={80} height={80} bind={params.amount} />
        <Text x={116} y={28} width={108} height={24}>Amount</Text>
        <Value x={116} y={58} width={108} height={24} bind={params.amount} />
    </Panel>
}
```

`bind` takes a parameter reference. `source` takes an analysis reference. For example, `analysis { level = peak(output); }` supplies `<Readout source={analysis.level} width={100} height={28} />`. A `value` observation returns the current left-channel scalar. A spectrum can take input, output or delta. `Canvas` uses named callbacks. `c.normalized(c.param)` returns the control position. `c.get(c.param)` returns the physical value. `c.live` and `c.rate` describe the live signal.

A `Knob`, `Slider` or `Drag` can wrap artwork. `XYPad` takes `bindX` and `bindY`. `Select` shows a choice menu. A Button can call a named handler or issue an action. Relative imports include the extension and stay inside the view directory. Components can take static values and parameter or analysis references. `mud ui Sound.mud --out MUD.d.ts` emits declarations for the project.

For an HTML view, `window.MUD` supplies `params`, `values`, `tempo`, `drag` and `subscribe`. `MUD.onAudio` supplies aligned input and output. `MUD.onSpectrum` supplies frequency bins. Each registration returns cleanup. The web player transport is a separate surface exposed as `parent.MUDPlayer`. See `mud search --docs "Web player transport"`.

```sh
mud doctor --fields sdk,cache,plugin_deps,jobs,next
mud build Sound.mud --out dist
mud validate Sound.mud --out dist --editor
```

`mud setup` fetches build dependencies. `MUD_TOOLS_DIR` and `MUD_CACHE` select tool and cache locations. Build parallelism uses `--jobs`, `MUD_JOBS`, `CMAKE_BUILD_PARALLEL_LEVEL`, then 6. Rebuild after source, asset or manifest changes. A failed build can leave older files in the destination.

| Product or check | Command and scope |
| --- | --- |
| Desktop | Local VST3 and standalone. macOS adds AU. `--universal` builds both Mac architectures. `--clap` and `--aax` request additional formats with separate host checks. |
| Native validation | Loads built plugins and compares audio against the kernel. On Mac inspect `vst3.max_abs` and `au.max_abs`. `--editor` exercises opening and reopening. Mac `--capture DIR` saves AU and VST3 images. |
| Layout | On macOS `mud snapshot Sound.mud --sizes 480x240,960x480 --canvas --out out/layout` runs both sizes in one WebKit session. `--time` and `--history` advance analyzer frames. |
| Native motion | On Mac `mud rehearse Sound.mud --capture out/take --at 0.5 --duration 1 --fps 30` captures a built VST3 with numbered frames, a manifest and audio. `--script events.json` adds timed gestures and expectations. |
| Player | On macOS or Linux `mud web Sound.mud --out out/play.html` embeds the editor and DSP. `mud validate Sound.mud --web out/play.html` uses Node.js. On Mac `--play` exercises WebKit playback and export. Match `--bpm` between build and validation. |
| Installer | `mud package Sound.mud` builds a versioned installer. `mud search --docs "Installers and signing"` covers platform credentials, signatures and notarization. |

## Results and errors

```sh
mud commands
mud search spectral peaks
mud describe analyze spectrum
mud search analyze spectrum coherence
mud search --docs "Stereo spectrum"
mud lang describe input other channel
mud lang list --context spectral
mud describe --errors
```

`mud search COMMAND fields` lists top-level result keys. `mud search COMMAND TERM` finds nested paths and required flags. `--fields points.0.dbfs` selects one row. `--fields points.hz,points.dbfs` returns both columns in order. A missing field on a row fails selection. A present null is an undefined measurement, for example an empty fit or an interval below the signal gate.

Plain output summarizes. `--json` gives structured results and diagnostics. `--full` expands tables. `--save out/report.json` retains the complete result while keeping stdout short. `--budget N` caps stdout in bytes even with `--full`. Use an explicit path or a saved report for large FFTs and grids.

For a failed command, check its exit status and the first diagnostic's file, position and hint. `mud inspect Sound.mud NAME` looks up a definition. `mud references Sound.mud NAME` lists uses. `mud affected Sound.mud NAME` shows dependents. `mud lang complete Sound.mud --at 5:18` uses a one-based cursor even in incomplete source.

`mud try Sound.mud --expr 'input' --compare --bench` runs an in-memory replacement. A named binding can follow the filename. `mud edit Sound.mud output --expr 'input * amount'` previews a checked edit on the gain starter. `--apply` writes it. `--expect 'input'` on an edit requires that prior expression. Measurement expectations use numeric result paths and inclusive ranges.
