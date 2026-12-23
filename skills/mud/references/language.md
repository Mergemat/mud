# MUD language

## DSP in one page

These programs apply the same linear gain. Set `amount` to 1 for unity or 0.5 for about −6.02 dB. The difference is when MUD reads the control and how much work runs.

```mud
plugin Level "Wlvl" {
    param amount: Float = 0.7 in 0..1 smooth 15ms;
    process {
        let wet = input * amount;
        observe difference = input - wet;
        output = wet;
    }
}
```

`process` runs once per channel per internal frame. `input` and `other` read the original pair. Each channel owns its state. Each call to a stateful helper owns a separate history. Both arms of `select` run. Use `samplerate` for the internal rate. Units include `Hz`, `ms`, `dB` and unitless `Float`.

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

`input |> scale` owns one stereo FFT stream. Every hop captures the controls and visits each bin. `mask` is linear gain. A second stage call creates a second stream, so share `wet` between consumers. MUD aligns `input` for the subtraction. Put per-bin state inside the named stage.

To try the second program in an empty folder, save it as `Sound.mud`. Use `mud explain Sound.mud` to inspect the schedule and `mud search --docs "Stereo spectral processing"` to verify the difference signal. For a primitive, `mud lang search lowpass` returns its signature, units and execution scope.

For offline measurements, save `measure { report peak = read(0) |> samples |> abs |> max; }` as `Checks.mud` and run `mud analyze Checks.mud --input take.wav`. Use `mud lang list --context measure` for signatures and `mud search --docs "Measurement plans"` for repeated renders.

## Pipes

Use `|>` for a sequence of operations. `input |> lowpass(1200Hz, 0.707) |> tanh` means `tanh(lowpass(input, 1200Hz, 0.707))`. Each step receives the previous result as its first argument. A stage with no additional arguments can omit the parentheses.

Pipes run left to right after arithmetic. `a - b |> abs` takes the absolute difference. Use `(a |> abs) - b` to transform only `a`. Reuse a `let` binding at a branch. Calling the same processor twice can create separate state.

The same rule applies offline. `read(0) |> render(64) |> slice(500ms, 1s) |> samples |> rms` measures the second half of the first second after rendering the full input.

## Sample example

```mud
plugin Level "Wlvl" {
    param level: dB = 0dB in -48dB..12dB smooth 10ms;
    process {
        let scaled = input * gain(level);
        observe tap = scaled;
        output = scaled;
    }
}
```

## Init

`mud init Glow` creates a folder. `mud init` uses the current one. An empty project gets `Sound.mud` with bare gain, `View.mudx`, `mud.toml`, and a `.gitignore` for `out/` and `dist/`. Run `mud render audition Sound.mud` inside Glow. For an editable UI, see [View](views.md#view).

`mud init Glow --vendor "My Studio"` sets the VST3 and AU creator. To change it, edit `mud.toml` beside the entry file, e.g. `vendor = "My Studio"`. Missing file defaults to MUD. Use 1–63 ASCII characters, including a letter or digit. Internal spaces and `._+-&'()` are allowed. Rebuild, replace installed copies and rescan. Plugin IDs stay stable.

Existing files stay untouched. In a folder with one `.mud` file MUD checks and reuses it. With multiple files use `mud init --name Glow` to select `Glow.mud`. Use `mud new` for individual files.

## Plugin codes

`mud new Name.mud` writes a fresh four-character code once. Keep it with your effect, even after moving the source. For a specific ID use `mud new Name.mud --code Ab23`. For a different effect copied from a template, assign its own code before shipping. Never reuse an example ID.

`mud check A.mud B.mud` checks the entry points together. Repeated codes conflict even when the casing differs. Check your own catalogue before publishing. MUD has no global registry. Codes determine the AU subtype, VST3 class and bundle ID. The name determines the output paths, so use distinct names in one folder.

## Parameter labels

The plugin name is an ASCII identifier. Give each effect its own four-character alphanumeric code starting with an uppercase letter. Keep this code and all parameter IDs stable across releases. An optional host-facing label follows the ID, e.g. `param timeL "Time L": ms = 200ms in 1ms..500ms;`. Renaming the label preserves automation. Use `timeL` for code, state, the CLI and `MUD.set`. Names are unique, 1–31 ASCII letters, digits, spaces or `_+/-%.()#&` with no outer spaces. Without a label, the ID is displayed. Use semicolons and `//` comments.

Use `param cutoff: Hz = 1000Hz in 20Hz..20000Hz log smooth 5ms version 2;` for logarithmic host automation. For a discrete grid use `param shift: Float = 0 in -12..12 step 1;`. Steps must include the endpoints and default. Append `version N` before the semicolon on new parameters, including choices, using a higher introduction version than existing parameters (default 1). Keep published ranges, mappings, versions and IDs stable.

For a menu use `param mode: Choice = Stereo { Mono=0, Stereo=1 };`. See `mud search --docs Choice` for labels and editor binding.

## Choice parameter

Declare a menu with `param mode "Mode": Choice = Stereo { Mono=0, Stereo=1 };`. Use 2–64 ascending values and a named default. DSP reads the selected number. The CLI accepts a label or a number, e.g. `--set mode=Mono` or `--set mode=0`. In a native editor use `<Select bind={params.mode} width={120} height={28}/>`. A `Toggle` works for two choices. Keep released IDs and values stable.

## Input channels and taps

For per-frequency control, use a spectral block. See [Spectral DSP](spectral.md). In a sample processor, `process` runs for each frame, once per channel. `input` and `other` are the original samples on this channel and the opposite channel. In mono they are equal. `channel` is 0 or 1. `samplerate` is in Hz. `pi` and `tau` are constants. Assign one Float to `output`. A named `observe` binds a value like a let and makes it available to the renderer's `--tap` option.

Native effects with independent channels also accept matching quad, 5.1, 7.1 and 7.1.4 layouts. Each channel has its own DSP history, including the LFE. The editor meters the first pair. Using `other`, `channel`, opposite-channel bins, MIDI, samples, stereo impulse responses, stems or external inputs restricts the main bus to mono or stereo.

## State and smoothing

Declare `state previous = 0;` at plugin scope. In the processor, copy it with `let old = previous;` before updating `previous = input;`. Each channel owns its own state. A state assignment takes effect immediately. Use `let` for a snapshot and `let mut` for a local that you reassign within the frame. Parameter values move linearly over the specified smoothing interval after the first block. The first block starts at the requested values. A processor reset restores initial state values, clears delay memory and restarts oscillators.

## Voice banks and bounded iteration

```mud
plugin Slots "Stk8" {
    state voice[8] = { level: 0, key: 0 };
    process {
        let mut active = 0;
        for i in 0..8 {
            voice[i].key = midiKey(i);
            voice[i].level = midiVelocity(i);
            active = active + select(voice[i].level > 0, 1, 0);
        }
        observe occupancy = active / 8;
        output = input;
    }
}
```

Use `--tap occupancy` to inspect voice allocation while the audio passes through. Two slots with positive velocity give 0.25. The literal loop bounds determine the number of slots.

Use `state level[8] = 0;` for one value per voice, a record for named fields, or `buffer lines[8] = 500ms;` for independent delay lines. Index with a literal or loop counter. Each iteration owns its own call sites, including phase, filter and helper state. Voice clocks and state keep running through releases. MUD skips private sample reads and oscillator math behind a zero voice gain or an inactive select branch when it can do so safely. Shared values still run. Use increasing literal ranges with an exclusive upper bound. MUD expands them before type checking and enforces the DSP work limit.

## Delay buffer

Declare `buffer memory = 2s;` at plugin scope for `process` or inside the sample function that owns it. Read with `let sample = read(memory, 40ms);` and advance once per frame with `write(memory, x);` where `x` is the signal. Tap ages interpolate linearly between samples and clamp to 1 sample through the declared length. Age 1 means the most recent write. Read before writing for a conventional delay. Declare `tail 3s;` to report the time a host should allow for decay.

Each call gets an independent delay line per channel. Functions cannot access a plugin-level buffer. Use a fixed oversampling factor. The total duration across all expanded buffers times that factor cannot exceed 120 seconds per channel.

## Lookahead and latency

Declare `latency 240;` when your DSP already delays the signal by 240 host samples. At 1× use `read(line, 240 / samplerate)` before writing. Keep both dry and processed paths aligned. MUD adds this amount to engine latency for host compensation, bypass and `render --align`. Musical echoes and reverb tails need no latency declaration.

## Feedback

A buffer stores exactly what you pass to `write`. Reading the previous value before writing lets you feed part of it back. Each channel owns its buffer. Check the spacing and level of successive returns with an impulse render and `mud analyze decay`.

## Convolution

Declare `impulse room "Room.wav";` beside `tail 2s;`, then use `output = lerp(input, room(input), mix);` in `process`. MUD embeds the WAV, resamples on prepare and uses a direct FIR head plus partitioned FFT tail with zero added latency. Mono applies the same IR to both channels, stereo filters left and right separately. Use fixed 1× quality and mono or stereo WAV at 8–192 kHz. Both the assets and the active calls have a two-second total budget, with at most eight calls.

## Dynamics

`envelope(input, 5ms, 80ms)` tracks absolute peaks with separate attack and release time constants. `compressorGain(sidechain, -18dB, 4, 5ms, 80ms)` returns the linear gain of a hard-knee peak compressor. Multiply that gain by `input`. For stereo linking pass `max(abs(input), abs(other))` as the detector. Both functions own independent per-channel state in `process`.

## Filters

`lowpass(input, 1000Hz, 0.707)` calls a two-pole state-variable filter. The last argument is Q (0.05–100). `highpass` and `bandpass` use the same arguments. Bandpass has unity gain at the center frequency. Every call has separate state. To observe a band and use it in the output, assign the result once with `observe band = lowpass(input, cutoff, q);` and reuse `band`. Check level and phase with `mud analyze response Sound.mud --hz 1000`.

## Units

- Types are `Float`, `Bool`, `Hz`, `ms` and `dB`. Write `1.5`, `true`, `440Hz`, `20ms`, `1s`, `-3dB`. Seconds become milliseconds. Parameters are numeric. Use unit suffixes in ranges, too.
- Add, subtract, compare or take the remainder of like units. Scale by a Float. Divide like units for a Float, e.g. `cutoff / samplerate`. Multiplying Hz by ms gives cycles. `1 / rate` for a frequency gives a period in ms. Divide by `1Hz`, `1dB` or `1ms` to get a plain number.

## Math, gain and phasor

- `gain(db)` converts dB to amplitude. `phasor(rate)` uses a frequency in Hz and returns a phase in [0, 1). Each call site owns a phase. Use `sin(tau * phasor(rate))` for a sine.
- `saw(220Hz)` and `square(220Hz)` use polyBLEP edge correction to reduce aliasing. They mute at zero and at or above Nyquist. Use them in `process`.
- Math includes `abs min max clamp lerp sqrt exp exp2 log log2 log10 pow cos sin tan atan atan2 tanh floor ceil round fract`. Use `select(condition, yes, no)` for a choice. Both branches evaluate, so guard divisors and logarithms at their inputs.

## Functions

Pass signals and parameters explicitly. Helpers may keep private state. Each call site, including a nested call, gets independent cells per channel and per FFT bin. Compute once and share a `let` for shared history. Both sides of `select` run. Sample functions can own delay buffers. Keep `phasor` in `process`.

```mud
plugin History "Hst1" {
    fn previous(x: Float) -> Float {
        state last = 0;
        let saved = last;
        last = x;
        return saved;
    }
    process {
        let a = previous(input);
        let b = previous(other);
        observe partner = b;
        output = a;
    }
}
```

Each call returns zero on its first frame. The next frame returns the previous input to that particular call. Use `--tap partner` to inspect the second history.

## Inputs

Within `process`, `sidechain` and `otherSidechain` read the current and opposite channels of the first auxiliary input. Use `sidechain(2)` and `otherSidechain(2)` to read the second. The highest literal bus number (1–4) determines the number of native inputs after the main bus. A mono key feeds both channels. A disabled bus reads as zero. Repeat `--sidechain` in bus order, e.g. `--sidechain kick.wav --sidechain snare.wav`.

```mud
process {
    stem clean = input;
    stem aux = sidechain(2);
    output = clean;
}
```

Each `stem` is a Float signal, a named tap and an optional native output bus. Hosts enable stems independently in declaration order. Each follows the main output’s mono or stereo layout. Use up to eight stems with names up to 31 characters. Stems and multiple sidechains require fixed 1× processing. All outputs must share the same spectral latency. An explicit `latency` declaration applies to every bus, so align your own lookahead paths.

For a MIDI effect use `midiNote(60)` (held velocity) or `midiCC(1)`. Pass a literal 0–127. Each returns 0–1, initially zero. A note reports the highest held velocity across channels. A CC reports its latest value. Note-off, sustain and CC 120/123 act on the sending channel. Inputs activate the corresponding native buses. A MIDI-controlled effect uses AU type aumf.

## Instruments

Start with `mud init Keys --kind instrument`. Use `midiKey(0)` and `midiVelocity(0)` to follow the first voice. The highest literal slot selects the voice count. Velocity falls to zero on release, keeping the key for the envelope tail. Sustain (CC64) holds notes. When full, the oldest voice gives way to the newest note. A released slot can resume a stolen note that is still held.

A voice belongs to a channel and key. Use `midiChannel(0)` (1–16), `midiBend(0)` (−1 to just under 1), `midiPressure(0)`, `midiPolyPressure(0)` or `midiSlide(0)` (CC74). Pressure and slide return 0–1. For a controller with ±48-semitone per-note bend use `midiKey(0) + 48 * midiBend(0)`. Match the bend range on the controller.

Set `kind` in `mud.toml` beside the entry point. `"effect"` (default) and `"analyzer"` take audio in and out. Use `"instrument"` for a synth or sampler (AU aumu), or `"generator"` for a free-running source (AU augn). Both are output-only. Read MIDI explicitly in an instrument. A generator cannot request MIDI. Only plugins with an audio input can request a sidechain. Choose the kind before publishing.

## Multisampling

For a sampled instrument, place the WAVs beside `mud.toml` and set

```toml
samples = [{root = 36, file = "bass.wav"}, {root = 72, file = "high.wav"}]
```

Use `sampleVoice(midiKey(0), elapsed)` with elapsed time in ms since note-on. The nearest MIDI root plays at the transposed rate. Midpoints use the lower root. Advance each voice’s clock and shape its amplitude separately. For loops and bends, integrate your own position and use `sampleAt(position, speed, key)`, `sampleRoot(key)` and `sampleDuration(key)`. Speed describes the playhead ratio. The keyed duration is the original clip length.

Use 1–128 distinct roots (0–127). The plugin embeds up to 524,288 frames per zone and 2,097,152 total. The editor’s replaceable sample is independent.

## Sample files

`sampleDuration()` returns the length in ms. Use `sampleAt(position)` for continuous playback. Each call tracks its own read speed for band-limited interpolation. For grains, seeks or loop wraps use `sampleAt(position, speed)` with signed playback ratio (2 for an octave up, −1 for reverse). The position still controls the read head. Filtering is bounded to 384 taps. Automatic mode treats jumps over 32 source frames as seeks. Positions outside the file read as zero. Mono feeds both channels. The native editor accepts one WAV or AIFF by drag and drop, at 8–192 kHz. Clips longer than 24 million frames stream from disk with read-ahead, up to 2,147,483,647 frames. The loader prepares a reduced-bandwidth copy of the file in memory (up to 64 MiB). Cold live seeks use it immediately and restore the upper frequencies over 5 ms when full-resolution audio arrives. Offline processing waits for full resolution. DAW sessions reference the absolute path. Export a user preset to collect the audio beside it.

`mud render Sound.mud --sample keys.wav --signal silence --at 0:@note60=110 --at 1:@note60=0 --out note.wav`

Use `sample = "Keys.wav"` in `mud.toml` to bundle a WAV beside the manifest (up to 524288 frames). Clearing a user sample restores it. The CLI accepts `--sample` independently of `--input`. Browser previews use the bundled file.

## Pitch tracking

In `process`, call `let f = pitchHz((input+other)*.5, 65Hz, 900Hz);` once. Read `pitchConfidence()` afterwards (0–1). Each channel tracks one voice. Feed both the same signal to link stereo. Frequency holds its last estimate when confidence falls, so gate corrections on confidence. The bounds select a range within 65–1500 Hz. Every ~1.5 ms the tracker compares up to 12 ms against earlier audio. After silence it uses the available overlap. No lookahead. Initial pitch detection takes longer for low notes.

`nearestNote(pitch, first, mask, ...)` snaps a fractional MIDI pitch to the closest enabled key. Each of 1–11 masks covers 12 notes starting at first, then first+12, and so on. Add powers of two to enable keys. With first=60, 1 means C4, 2 means C♯4 and 4095 enables the octave. Masks round to integers. Ties go up. An empty keyboard returns −1. Keys outside 0–127 are ignored.

## MIDI events

`mud render Name.mud --input main.wav --sidechain key.wav --at 0.1:@note60=127 --at 0.4:@note60=0 --at 0.5:@cc1=64 --out wet.wav`

Match WAV rates. Short sidechains are zero-padded. Add `/2` for MIDI channel 2, e.g. `--at 0:@note60/2=100 --at 0.2:@bend/2=-4096 --at 0.4:@note60/2=0`. Channel defaults to 1. Use `@pressure/2`, `@poly60/2` and `@cc74/2` for expression. Values use 0–127 except pitch bend (−8192 to 8191).

Inside `process`, `sendNote(1, midiKey(0)+12, midiVelocity(0));` follows voice 0 an octave up on channel 1. Each statement owns one gate. A positive velocity opens it, zero releases it, and changing the key or channel sends note-off before note-on. `sendCC(1, 74, midiSlide(0));` sends a controller on changes. Both read the left channel once per host frame, with 0–1 levels. Limit output to 128 statements and 512 messages per native block. Extra note-off slots protect held notes. Route MIDI in a host that supports plugin MIDI output. Web playback has no external MIDI buses.

`mud render Sound.mud --at 0:@note60=100 --at 1:@note60=0 --midi-out notes.mid --out audio.wav` saves the outgoing events alongside the audio. Tempo and meter changes are included. The MIDI file follows the input timeline, even with `--align`. Held notes are closed when the clip ends.

## DSP modules

Split a multi-stage processor by responsibility. Keep the public controls and routing in `Sound.mud`. Put a stage's typed functions, state and related declarations together. A small effect can stay in one file.

`Sound.mud`

```mud
plugin Meter "Metr" {
    include "dsp/Level.mud";
    process {
        let level = input |> trackLevel(0.1, 5ms);
        observe envelope = level;
        output = input;
    }
}
```

`dsp/Level.mud`

```mud
fn trackLevel(x: Float, amount: Float, lag: ms) -> Float {
    buffer history = 50ms;
    state level = 0;
    level = lerp(level, abs(x), amount);
    let delayed = read(history, lag);
    write(history, level);
    return delayed;
}
```

An `include` inserts declarations into the same scope. Omit the plugin wrapper in included files and use distinct names. Keep paths inside the plugin directory. Pass controls to functions explicitly. This function owns the smoothing and delayed meter history. The audio path stays dry. Bind a result once to share its history.

Run `mud check Sound.mud` and `mud test Sound.mud` on the entry. After splitting existing code, compare aligned renders with identical inputs, automation and settings.

## Includes and edits

Query dependencies with `mud references FILE NAME` or `mud affected FILE NAME`. Preview a new let, observe or output expression with `mud edit FILE NAME --expr 'input * 0.5'`. Add `--apply` to write the checked edit. `--expect 'input'` requires an unchanged prior expression.

## Tempo

In `process`, `ppq`, `barStart`, `loopStart` and `loopEnd` use quarter notes. Read `playing`, `looping`, `hasPosition` and the time signature (`meterTop`, `meterBottom`). Offline playback starts at zero in 4/4. For a seek, meter change, loop or stop use `--at 0:@meter=7/8 --at 0:@ppq=8.75 --at 1:@loop=7..10.5 --at 2:@loop=off --at 3:@playing=false`. Set `@barStart` when the bar grid changes.

`beat` is the current quarter-note duration in ms. `bpm` is a Float. `hasTempo` is true when the host supplies a valid tempo. These names also work in spectral processors and functions. Without host tempo, `beat` is 500 ms and `bpm` is 120. A DAW or wrapper can provide a default tempo. Avoid using these names for your own variables.

```mud
plugin Clock "Wrpt" {
    process {
        observe hostClock = select(hasTempo, 1, 0);
        output = input;
    }
}
```

Render with `--tap hostClock --bpm 120 --at 1:@bpm=off`. The tap changes from one to zero at one second. The fallback stays at 120 BPM, so the value of `bpm` alone cannot tell you whether the host supplied tempo.

## Beat automation

A quarter note is `beat`, a dotted eighth `beat * 0.75`, and an eighth-note triplet `beat / 3`. Buffer limits still apply. The host updates once per block. Smooth abrupt changes in the processor when needed. `--bpm 96` simulates a host during render, render audition, analyze probe, analyze sweep, analyze response, snapshot, bench and web playback. Use `--at 1:@bpm=120` or `--at 2:@bpm=off` with render or render audition. CLI tempo accepts 1 to 1,000 BPM.

## Oversampling

`oversample 4;` fixes the rate. For a host menu and automation use a `Choice` at plugin scope.

```mud
plugin Bend "Wbnd" {
    param quality "Quality": Choice = High { Eco=1, Normal=2, High=4, Ultra=8 };
    oversample quality offline 8;
    process { output = input; }
}
```

Pick factors from 1, 2, 4, 8, 16, 32. `offline 8` or `offline bounceMenu` applies to native bounces, Save WAV and `render` or `render audition` with `--offline`. Omit it to follow live settings. MUD crossfades changes with fixed latency. `samplerate` follows the active factor. Buffers require fixed quality. For FFT effects see [Hop and latency](spectral.md#hop-and-latency).

`Choice` provides named numbers to DSP and `MUD.params`. Use 2–64 ascending values and a named default. Try `mud render Bend.mud --set quality=Eco --at 1:quality=High --align --out wet.wav` or `mud bench Bend.mud --set quality=4`.

## Model

Declare `model tube "weights.json";` inside the plugin, then use `let wet = tube(input);` in process. Pass Float features in training order. Each call site has independent recurrent state per channel. Sample rate and oversampling change the recurrence speed. Test at the training rate first.

Version 1 accepts 1–16 inputs, 1–16 layers up to width 64, one scalar output. Use lowercase linear, tanh, relu, sigmoid, gru or lstm. Simple weights

```json
{"version":1,"inputs":1,"layers":[
  {"type":"linear","weight":[[1.5]],"bias":[0]},
  {"type":"tanh"}
]}
```

Use `mud inspect Name.mud --fields models` and `mud bench Name.mud --automate`. Models compile into native and web products. No model service is needed. Use trusted weights and measure deadlines before playback.

## Write the processor

`Sound.mud` connects the [DSP modules](#dsp-modules) and exposes parameters and observations. `View.mudx` owns interaction and drawing. An example of a measurable path inside an existing plugin follows. Keep its generated name and code. If replacing `amount`, update the editor bindings too.

```mud
plugin Trim "Tmx1" {
param trim: dB = 0dB in -24dB..12dB smooth 10ms;
process {
    observe scaled = input * gain(trim);
    output = scaled;
}
analysis {
    level = peak(output);
}
}
```

Check a settled −18 dBFS sine at +6 dB. Expect −12 dBFS sample peak for a tone that lands on its peak. Change trim under a held signal and inspect the transition separately. Capture an intermediate value with `mud render Sound.mud --tap scaled --out out/scaled.wav`. Add an observation before and after a suspect stage to locate the first divergence.

- **Time and state.** Process runs once per channel per frame. `input` and `other` read the original pair. Each channel has its own state. Save the previous value in a let before writing state. A stateful helper owns separate history at each call site. Compute once and reuse the result when paths must share history. Both arms of `select` execute.
- **Timing.** Use units on time and frequency literals. Derive steps from `samplerate`. Read a delay buffer before advancing it, write once per frame and handle changes of tap position deliberately. A moving read head bends pitch. For a clean jump, crossfade two taps. Bound feedback and test decay after input stops. Declare the host tail separately.
- **Stages.** Use a let for branches and `input |> shape(drive) |> tame` for serial work. For zero added latency, use `bellGain` in a spectral stage to drive minimum-phase filters. Check detector attack separately. Use `mask` or complex outputs for FFT resynthesis. With a unity mask check the recombined signal against dry after latency compensation. Use `peakHz` to locate a partial and `phaseAdvance` to carry it across hops. Read `resolution` and `hop` from the active transform. Check the rendered `latency_samples` at each host rate.
- **Quality.** Compare the fast and high-quality paths on identical input. Drive a high tone and look for folded energy. Test switching during playback and repeat with `--offline` if bounce settings differ. Oversampling changes the internal sample rate. Check envelope times, delay lengths and recurrent models again. A low reported latency says nothing about how fast a detector acquires a note.

**Before tuning CPU**, inspect the compiled path at the session rate. `mud inspect Sound.mud --rate 96000 --block 64 --fields workload` shows the internal rate, latency and one row per transform call. Check repeated stage names, FFT size, hops per second and whether MUD can share a stereo mask. A small focus band still visits every bin. Read [the spectral loop](spectral.md#stereo-spectral-processing) before choosing a window or adding a second detector. For a sample effect, try 1× first and measure what oversampling buys on the same signal. For an instrument, fill the voice pool and check sustained notes and release tails.

Open `spectral.md` for FFT inputs and outputs, per-bin state, hop size, overlap, quality menus and spreading work across callbacks.
