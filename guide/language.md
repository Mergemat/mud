# MUD language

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

`mud init Glow` creates a folder. `mud init` uses the current one. An empty project gets `Sound.mud` with bare gain, `View.mudx`, `mud.toml`, and a `.gitignore` for `out/` and `dist/`. Run `mud audition Sound.mud` inside Glow. For an editable UI, see [View](views.md#view).

`mud init Glow --vendor "My Studio"` sets the VST3 and AU creator. To change it, edit `mud.toml` beside the entry file, e.g. `vendor = "My Studio"`. Missing file defaults to MUD. Use 1–63 ASCII characters, including a letter or digit. Internal spaces and `._+-&'()` are allowed. Rebuild, replace installed copies and rescan. Plugin IDs stay stable.

Existing files stay untouched. In a folder with one `.mud` file MUD checks and reuses it. With multiple files use `mud init --name Glow` to select `Glow.mud`. Use `mud new` for individual files.

## Plugin codes

`mud new Name.mud` writes a fresh four-character code once. Keep it with your effect, even after moving the source. For a specific ID use `mud new Name.mud --code Ab23`. For a different effect copied from a template, assign its own code before shipping. Never reuse an example ID.

`mud check A.mud B.mud` checks the entry points together. Repeated codes conflict even when the casing differs. Check your own catalogue before publishing. MUD has no global registry. Codes determine the AU subtype, VST3 class and bundle ID. The name determines the output paths, so use distinct names in one folder.

## Parameter labels

The plugin name is an ASCII identifier. Give each effect its own four-character alphanumeric code starting with an uppercase letter. Keep this code and all parameter IDs stable across releases. An optional host-facing label follows the ID, e.g. `param timeL "Time L": ms = 200ms in 1ms..500ms;`. Renaming the label preserves automation. Use `timeL` for code, state, the CLI and `MUD.set`. Names are unique, 1–31 ASCII letters, digits, spaces or `_+/-%.()#&` with no outer spaces. Without a label, the ID is displayed. Use semicolons and `//` comments.

## Input channels and taps

For per-frequency control, use a spectral block. See [Spectral DSP](spectral.md). In a sample processor, `process` runs for each frame, once per channel. `input` and `other` are the original samples on this channel and the opposite channel. In mono they are equal. `channel` is 0 or 1. `samplerate` is in Hz. `pi` and `tau` are constants. Assign one Float to `output`. A named `observe` binds a value like a let and makes it available to the renderer's `--tap` option.

## State and smoothing

Declare `state previous = 0;` at plugin scope. In the processor, copy it with `let old = previous;` before updating `previous = input;`. Each channel owns its own state. A state assignment takes effect immediately. A let binding is immutable. Parameter values move linearly over the specified smoothing interval after the first block. The first block starts at the requested values. A processor reset restores initial state values, clears delay memory and restarts oscillators.

## Delay buffer

Declare `buffer memory = 2s;` at plugin scope. Read with `let sample = read(memory, 40ms);` and advance once per frame with `write(memory, input);`. Tap ages interpolate linearly between samples and clamp to 1 sample through the declared length. Age 1 means the most recent write. Read before writing for a conventional delay. Declare `tail 3s;` to report the time a host should allow for decay.

## Feedback

```mud
plugin Echo "Wech" {
    buffer memory = 1s;
    tail 3s;
    process {
        observe repeat = read(memory, 200ms);
        write(memory, input + repeat * 0.5);
        output = lerp(input, repeat, 0.4);
    }
}
```

Read before writing. This loop halves the amplitude on each return (−6.02 dB). Each channel has its own history. Check the spacing and level with `mud render Echo.mud --signal impulse --seconds 3 --out tail.wav` and `mud decay tail.wav --period-ms 200`.

## Filters

```mud
plugin Split "Wspl" {
    state low = 0;
    process {
        let pole = exp(-tau * (250Hz / samplerate));
        low = low + (1 - pole) * (input - low);
        observe high = input - low;
        output = high;
    }
}
```

This one-pole lowpass follows the input. Subtraction gives a complementary highpass. Set `output = low;` for the low band. The pole formula approximates a 250 Hz corner. Measure the actual level and phase with `mud response Split.mud --hz 250`.

## Units

- Types are `Float`, `Bool`, `Hz`, `ms` and `dB`. Write `1.5`, `true`, `440Hz`, `20ms`, `1s`, `-3dB`. Seconds become milliseconds. Parameters are numeric. Use unit suffixes in ranges, too.
- Add, subtract, compare or take the remainder of like units. Scale by a Float. Divide like units for a Float, e.g. `cutoff / samplerate`. Multiplying Hz by ms gives cycles. `1 / rate` for a frequency gives a period in ms. Divide by `1Hz`, `1dB` or `1ms` to get a plain number.

## Math, gain and phasor

- `gain(db)` converts dB to amplitude. `phasor(rate)` uses a frequency in Hz and returns a phase in [0, 1). Each call site owns a phase. Use `sin(tau * phasor(rate))` for a sine.
- Math includes `abs min max clamp lerp sqrt exp exp2 log log2 log10 pow cos sin tan atan atan2 tanh floor ceil round fract`. Use `select(condition, yes, no)` for a choice. Both branches evaluate, so guard divisors and logarithms at their inputs.

## Functions

Pass signals and parameters explicitly. Helpers may keep private state. Each call site, including a nested call, gets independent cells per channel and per FFT bin. Compute once and share a `let` for shared history. Both sides of `select` run. Keep delay buffers and `phasor` at process scope.

```mud
plugin Smooth "Smth" {
    fn low(x: Float, pole: Float) -> Float {
        state y = 0;
        y = x + pole * (y - x);
        return y;
    }
    process {
        let pole = exp(-tau * (800Hz / samplerate));
        output = low(low(input, pole), pole);
    }
}
```

## Inputs

Within `process` use `sidechain` and `otherSidechain` for the current and opposite external channel. Missing input is zero. For a MIDI effect use `midiNote(60)` (held velocity) or `midiCC(1)`. Pass a literal 0–127. Each returns 0–1, initially zero. Channels share the latest value. Note-off clears the key. CC 120 or 123 clears all notes. Inputs activate the corresponding native buses. A MIDI-controlled effect uses AU type aumf.

## Instruments

Start with `mud init Keys --kind instrument`. Use `midiKey(0)` and `midiVelocity(0)` to follow the first voice. The highest literal slot selects the voice count. Velocity falls to zero on release, keeping the key for the envelope tail. Sustain (CC64) holds notes. When full, the oldest voice gives way to the newest note.

Set `kind` in `mud.toml` beside the entry point. `"effect"` (default) and `"analyzer"` take audio in and out. Use `"instrument"` for a synth or sampler (AU aumu), or `"generator"` for a free-running source (AU augn). Both are output-only. Read MIDI explicitly in an instrument. A generator cannot request MIDI. Only plugins with an audio input can request a sidechain. Choose the kind before publishing.

## Sample files

`sampleDuration()` returns the length in ms. `sampleAt(25ms)` reads the current channel with linear interpolation at the file's rate. Positions outside the file read as zero. Mono feeds both channels. The native editor accepts one WAV or AIFF by drag and drop, up to 24 million frames at 8–192 kHz. Sessions reference the absolute path.

`mud render Sound.mud --sample keys.wav --signal silence --at 0:@note60=110 --at 1:@note60=0 --out note.wav`

Use `sample = "Keys.wav"` in `mud.toml` to bundle a WAV beside the manifest (up to 524288 frames). Clearing a user sample restores it. The CLI accepts `--sample` independently of `--input`. Browser previews use the bundled file.

## Pitch tracking

In `process`, call `let f = pitchHz((input+other)*.5, 65Hz, 900Hz);` once. Read `pitchConfidence()` afterwards (0–1). Each channel tracks one voice. Feed both the same signal to link stereo. Frequency holds its last estimate when confidence falls, so gate corrections on confidence. The bounds select a range within 65–1500 Hz. Every ~1.5 ms the tracker compares up to 12 ms against earlier audio. After silence it uses the available overlap. No lookahead. Initial pitch detection takes longer for low notes.

`nearestNote(pitch, first, mask, ...)` snaps a fractional MIDI pitch to the closest enabled key. Each of 1–11 masks covers 12 notes starting at first, then first+12, and so on. Add powers of two to enable keys. With first=60, 1 means C4, 2 means C♯4 and 4095 enables the octave. Masks round to integers. Ties go up. An empty keyboard returns −1. Keys outside 0–127 are ignored.

## MIDI events

`mud render Name.mud --input main.wav --sidechain key.wav --at 0.1:@note60=127 --at 0.4:@note60=0 --at 0.5:@cc1=64 --out wet.wav`

Match WAV rates. Short keys are zero-padded. CLI event values use 0–127. The offline web player has no external buses.

## Includes and edits

For separate files, put `include "Model.mud";`, `include "Processor.mud";` and optionally `view "View.mudx";` inside the plugin. Included files contain declarations without the plugin wrapper. Paths stay inside the plugin directory. Check the entry file.

Query dependencies with `mud references FILE NAME` or `mud affected FILE NAME`. Preview a new let, observe or output expression with `mud edit FILE NAME --expr 'input * 0.5'`. Add `--apply` to write the checked edit. `--expect 'input'` requires an unchanged prior expression.

## Tempo

`beat` is the current quarter-note duration in ms. `bpm` is a Float. `hasTempo` is true when the host supplies a valid tempo. These names also work in spectral processors and functions. Without host tempo, `beat` is 500 ms and `bpm` is 120. A DAW or wrapper can provide a default tempo. Avoid using these names for your own variables.

```mud
plugin Repeat "Wrpt" {
    buffer line = 2s;
    tail 2s;
    process {
        let interval = select(hasTempo, beat * 0.75, 375ms);
        observe echo = read(line, interval);
        write(line, input);
        output = lerp(input, echo, 0.45);
    }
}
```

## Beat automation

A quarter note is `beat`, a dotted eighth `beat * 0.75`, and an eighth-note triplet `beat / 3`. Buffer limits still apply. The host updates once per block. Smooth abrupt changes in the processor when needed. `--bpm 96` simulates a host during render, audition, probe, sweep, response, snapshot, bench and web playback. Use `--at 1:@bpm=120` or `--at 2:@bpm=off` with render or audition. CLI tempo accepts 1 to 1,000 BPM.

## Oversampling

`oversample 4;` fixes the rate. For a host menu and automation use a `Choice` at plugin scope.

```mud
plugin Bend "Wbnd" {
    param quality "Quality": Choice = High { Eco=1, Normal=2, High=4, Ultra=8 };
    oversample quality offline 8;
    process { output = 0.5 * tanh(input * 6); }
}
```

Pick factors from 1, 2, 4, 8, 16, 32. `offline 8` or `offline bounceMenu` applies to native bounces, Save WAV and `render` or `audition` with `--offline`. Omit it to follow live settings. MUD crossfades changes with fixed latency. `samplerate` follows the active factor. Buffers require fixed quality. For FFT effects see [Hop and latency](spectral.md#hop-and-latency).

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
