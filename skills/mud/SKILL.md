---
name: mud
description: Write, test, benchmark, and build native audio plugins with the MUD CLI. Use for .mud DSP, .mudx editors, WGSL shaders, .test.json suites, MIDI instruments, spectral processing, neural models, WAV analysis, and JUCE VST3, AU and standalone builds.
---

# MUD

Use the CLI and skill from the same kit. Run `mud --version`, `mud --help-all` and `mud guide list` to inspect the installed commands and offline topics. Use `mud <verb> -h` for flags. In a source checkout, invoke `./mud` from the repository root to use the checkout's compiler and guides.

## Start a project

```sh
mud new Orbit
cd Orbit
mud check
mud lint
mud test
```

`mud new` creates `Sound.mud`, `Sound.test.json` and `mud.toml`. Use `--instrument` for a MIDI synth or `--generator` for a source without audio input. In a directory containing `mud.toml`, commands with an optional plugin path default to `Sound.mud`. Elsewhere pass the file explicitly.

- Edit the existing project in place. Keep its four-character plugin code stable. Choose a distinct code for a new plugin.
- Run `mud check` after edits to catch syntax, units and attached view errors. Pass several plugin files together to detect code collisions.
- Run `mud lint --json` and inspect `findings`. Warnings exit 0. Review unread or hidden controls, unused code, disconnected delays and tests without assertions.
- Run `mud test` for the three built-in checks and the sibling test suite. Update tests when changing the starter DSP. A stale `trim` setting will fail if you remove that control.
- Fix failures before relying on later results. Exit 1 indicates a failed operation or test. Exit 2 indicates invalid usage, including a test filter that matched no cases. Check reported DSP faults even after exit 0.

## Inspect the plugin

| Command | Use |
|---|---|
| `mud map [FILE] --kind param` | List parameter names, types and source locations. Other filters are `state`, `fn` and `spectral`. |
| `mud show [FILE]` | Check defaults, latency, spectral stages, taps and kernel hash. |
| `mud show [FILE] NAME` | Inspect a parameter, locate a state or read numbered function source. |
| `mud guide lang` | Look up syntax, units, state, context objects and DSP recipes. |
| `mud guide lang list` · `mud guide lang gain` | List built-ins or look up one signature. Other queries search names and summaries. |

For automation, use `--json`. A choice control reports `Choice` and `mud show` includes `choices` and `default_choice`. Use the option label in `--set`. See [CLI and testing](references/cli.md).

## Write DSP

This complete effect can be saved as `Drive.mud`. Run `mud check Drive.mud`, `mud lint Drive.mud` and `mud test Drive.mud`.

```mud
plugin Drive { code: "Mdrv", oversample: 4 }

params {
    drive = 12dB in 0dB..30dB
    mix = 0.8 in 0..1
}

state dc = 0

fn process(x, ctx) {
    let k = gain(drive)
    let alpha = 1 - exp(-tau * (14Hz / ctx.rate))
    let shaped = tanh(x * k) / sqrt(k)
    dc += alpha * (shaped - dc)
    let wet = tap("wet", shaped - dc)
    lerp(x, wet, mix)
}
```

- Declare `plugin`, `param`, shared `state` and `fn` at file scope. Group declarations with `params { ... }` or `state { ... }`. Use `use "shared.mud"` for files and `//` for comments.
- A parameter's literals determine its unit. Use `Hz`, `kHz`, `ms`, `s` and `dB` with exact case. Convert dB to amplitude with `gain`. Continuous controls default to 10 ms smoothing. Choose `smooth: 0ms` only when abrupt changes are appropriate.
- `fn process(x)` runs per channel. For linked stereo, use `fn process(l, r)` and return a pair. Add `ctx` for host fields. Use `fn process(midi, ctx)` for a synth and `fn process()` for a generator.
- Return the final expression. Both arms of `if` run. Calculate the value first and write state outside the branches. Use helper functions for repeated operations. DSP has no runtime loops.
- A helper can declare local `state` inside its body. Each call site owns its local state. Read delay taps with `line.at(250ms)` before `line.push(x)`. A push advances the write pointer.
- For STFT processing use `@spectral(fft: 2048, overlap: 4)` on `fn process(bin, ctx)` or a named stage. Bind a stage result once and reuse it. Use distinct stage declarations for independent processing.
- Inspect reported latency with `mud show`. Fixed 4× oversampling adds 72 samples. A fixed 2048-point stage adds 2048 samples, or 2560 with `spread: true`. Quality selectors and explicit latency declarations can change the reported total.
- Use `param bypass = false` and `if bypass { x } else { wet }` for a switch. Set it with `--set bypass=true`.
- For sample-domain convolution, declare `state ir = impulse("hall.wav")` and call `ir.run(x)`. Rebuild after replacing the WAV. Set the host tail and include enough silence in test renders.
- To forward MIDI, use `midi.send_note(1, 64, midi.note(60))` or `midi.send_cc(1, 11, midi.cc(1))` in a function with a `midi` argument. Send once per voice outside branches. Inspect `midi_events` in `mud render --json`.

See [language and models](references/language.md), [diagnostics](references/errors.md), `mud guide spectral` and `mud guide traps`.

## Test and listen

`mud test` checks reset determinism, 31 vs 128 frame blocks and a 44.1/48/96 kHz stress grid. It discovers `<Stem>.test.json`. Use `--suite PATH` to override it or `--case NAME` to run matching cases without the built-ins.

This suite targets [the bundled compressor](examples/compressor.mud). The first window checks compression and the second checks that the dry signal returns after automation.

```json
[{
  "name": "mix returns to dry",
  "signal": "sine", "freq": 1000, "amp": 0.5, "rate": 48000, "seconds": 1.0,
  "set": ["threshold=-18", "mix=1"], "at": ["0.5:mix=0"], "align": true,
  "expect": {"faults": [0, 0]},
  "windows": [
    {"start": 0.2, "end": 0.45, "bands": [{"hz": [900, 1100], "gain_db": [-10, -5]}]},
    {"start": 0.7, "end": 0.95, "bands": [{"hz": [900, 1100], "gain_db": [-0.05, 0.05]}]}
  ]
}]
```

For the Orbit effect, run the following from the project directory. Use a fresh output directory for each audition.

```sh
mud audition --set trim=-6 -o out/ab
mud generate sine --freq 440 --seconds 3 -o out/tone.wav
mud render --input out/tone.wav --set trim=-6 --align -o out/wet.wav
mud analyze waveform out/wet.wav --against out/tone.wav --time 1..1.01 -o out/waveform.svg
mud analyze harmonics out/wet.wav --freq 440 --time 1..2 -o out/harmonics.png
mud analyze spectrogram out/wet.wav --against out/tone.wav --db=-12..12 -o out/diff.png
mud analyze response --set trim=-6 --hz 1000 -o out/response.svg
```

- Expect roughly −6 dB of gain at 1 kHz and near-zero group delay for this trim effect.
- Use `mud analyze waveform` to compare attacks on a shared amplitude scale. Add `--view overlay` to check alignment, or `--scale independent` to inspect quieter detail in stacked plots. Select a shorter `--time` range to see individual samples.
- Listen to `dry.wav` and `matched.wav` in the audition directory. Inspect `report.json`, `spectrum.png` and `spectrogram.png`. The raw difference is wet minus dry.
- Audition compensates latency automatically. For render use `--align`. In tests set `"align": true`. To capture an echo or release, add silence with `--tail SEC` when rendering or auditioning.
- For a note-triggered instrument, send note-on and note-off events. Try `mud audition --signal silence --at 0.1:@note60=110 --at 1:@note60=0 -o out/note` in a MIDI project.
- Use a steady sine for harmonics. Use an impulse response to investigate phase, ringing and group delay. Repeat nonlinear measurements at lower amplitudes. See `mud guide render`, `mud guide analyze` and `mud guide test`.

## Benchmark and build

Run `mud bench --rate 48000 --block 64 --automate --json`. At that setting the callback budget is about 1333 µs. Inspect `p99_us`, `max_us`, `deadline_misses` and `faults`. Aim for zero misses and faults. Timing depends on the machine, signal path and settings. See [performance](references/perf.md) and `mud guide perf`.

For a custom editor, set `view: "View.mudx"` in the plugin header. Check bindings and WGSL with `mud check`. Build and open the plugin to test interaction. See [views and shaders](references/ui.md) and `mud guide ui`.

Run `mud doctor` to check tools. Installed desktop kits include JUCE and a VST3 validator. Use `mud build --validate` for VST3 and standalone builds, plus AU on macOS. Validation covers the VST3. Copy the whole VST3 bundle and keep the Windows standalone EXE with its DSP DLL. For a C++ host, use `mud build --portable`. See `mud guide build`.

## Example sources

[Gain](examples/gain.mud) is a minimal effect. [Saturator](examples/saturator.mud), [compressor](examples/compressor.mud), [delay](examples/delay.mud), [spectral gate](examples/spectral_gate.mud) and [synth](examples/synth.mud) each have a sibling test suite.
