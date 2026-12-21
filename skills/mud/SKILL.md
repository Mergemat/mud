---
name: mud
description: Build and verify native audio effects, MIDI instruments, generators and analyzers with MUD. Use for mud.omarov.sh, .mud DSP, .mudx editors, audio measurements, VST3 and standalone builds on macOS, Windows and Linux, and Audio Units on macOS.
---

# MUD

In an empty folder, run `mud init .`. For an existing plugin, open its entry file. `Sound.mud` owns audio and parameters, `View.mudx` draws the editor and `mud.toml` sets product metadata.

`mud lang` shows the same control in two execution models. `process` runs per sample and channel. A named `spectral` call transforms the stereo pair once per hop. Reuse its result to share the work. For FFT timing and alignment, read `mud guide spectral "Stereo spectral processing"`.

Check the edit with `mud check Sound.mud`. Inspect the compiled schedule with `mud explain Sound.mud`. Audition with `mud audition Sound.mud` and measure deadlines with `mud bench Sound.mud --matrix --automate`. On macOS this runs in real time. Use `--unpaced` for a quick stress test.

Use `mud guide start` for a walkthrough, `mud lang search WORDS` for DSP, `mud search WORDS` for commands and `mud find WORDS` for reference sections. Read a single section with `mud guide TOPIC "Heading"`. Use `mud guide build` for native delivery.

## Choose the goal

**Start with the plugin.** Identify what the musician can play or control, how that changes the sound and what the editor should show. If the user gave only the MUD link, ask what plugin they want to build. For an instrument, establish the MIDI and voice behavior. For an effect, establish the signal path. Use a supplied recording or failing timestamp as a test case.

**Use the built-in tools first.** Search for the operation and the physical quantity. Render through the actual processor. Measure the result, listen to it and inspect the actual editor. Use custom analysis for the remaining question, on the same render. Keep intermediate files in `out/`. When the user wants only a plugin, do the verification privately.

## The loop

1. **Establish the baseline.** Read the entry file, manifest, view and tests. Save a short render of the existing behavior before editing. Record input, settings, sample rate and automation. For new work use dry audio, a known signal or an agreed reference.
2. **Plan the work.** Identify what runs per block, frame, channel, voice or FFT bin. Count calls to stateful helpers and named stages. Make one result serve every consumer that needs the same history. Get sound from input or MIDI to output. Connect the most important control through host automation to DSP and back to the editor. The processor must keep working with the editor closed.
3. **Try to disprove it.** Predict what will happen in two contrasting cases. Change one variable and check both. A passing compile and a non-silent WAV are weak evidence. If the result is unchanged, trace the signal before adding features.
4. **Review the result.** Audition at matched loudness. Measure at the original level. Look at the smallest intended layout, the most demanding live state and the transition between them. Fix the first reproducible defect, then replay that exact case.
5. **Protect and package.** Turn the important behavior into a repeatable assertion. Benchmark fixed settings and automation at the target block size. Include the heaviest selectable live combination, even when the user only asked about sound. Rebuild the requested products, validate them and inspect the files being delivered. Report concrete results and any checks that couldn't run.

## Enter a project

Check `mud --version` and respect project pins. Run `mud doctor` for missing tools. Use the [CLI archive](https://github.com/Mergemat/mud#download-mud) for the machine. Apple Silicon installations also support `mud update --check`.

For existing projects, read `mud.toml` and use the actual entry filename. For a new project, choose the routing before writing DSP.

| Plugin | Start | Input |
| --- | --- | --- |
| Effect | `mud init Orbit` | Audio, with optional MIDI and sidechain |
| Synth or sampler | `mud init Keys --kind instrument` | MIDI, no audio input |
| Free-running source | `mud init Drone --kind generator` | No audio or MIDI input |
| Analyzer | `mud init Scope --kind analyzer` | Audio |

Inside the project run `mud check Sound.mud`. Read the routing and controls with `mud inspect Sound.mud --fields kind,params.id,params.default,workload`. An effect controlled by MIDI still needs its audio input. Test a synth with notes over silence using the instrument check below.

Keep the four-character plugin code, parameter IDs and choice values stable across revisions. Assign a fresh code to a separate product. Change a host label independently of the ID. Set `vendor` and the plugin’s own `version` in `mud.toml`. Check with `mud inspect Sound.mud --fields name,vendor,kind,plugin_version`. For a large edit inspect callers with `mud references Sound.mud amount` before changing a declaration.

## Look up a capability

For DSP, `mud lang search low pass filter` returns the best signature, units, execution rules and example together. Use `mud lang describe binMag --json` for typed arguments, `mud lang list --context spectral` for valid names or `mud lang complete Sound.mud --at 5:18` for editor suggestions at a one-based line and column. Use the first error's range and fix hint. `mud describe --errors` lists the diagnostic codes.

For a working effect design, search `mud examples search WORDS`. Use `mud examples show NAME` to inspect its source or `mud examples run NAME --bench` to measure it without creating a project. Treat example settings as hypotheses to check against the requested sound.

```sh
mud find spectral peaks
mud spectrum --help
mud find spectrum coherence
mud find analyze fields
```

The first query searches command help and reference sections. The second shows accepted inputs. The third gives exact result paths, types and required flags for a measurement. The last lists top-level keys. Use concise keywords. When a product name misses, search for what you need to measure, such as harmonic distortion, impulse response or group delay.

Reports open with a summary. Use `--fields` for exact values, `--json` for machine comparisons and `--save out/report.json` to retain the complete result. `--full` can emit thousands of rows. A path like `points.0.hz` selects one row and `points.hz` selects the column. Null can mean the signal was too quiet or the fit failed. Check the input before interpreting it.

Read a section by passing the file and heading returned by `mud find`, for example `mud guide spectral "Callback timing"`. The file extension is optional.

## Write the processor

`Sound.mud` owns the signal, state, parameters and observations. `View.mudx` owns interaction and drawing. An example of a measurable path inside an existing plugin follows. Keep its generated name and code. If replacing `amount`, update the editor bindings too.

```mud
param trim: dB = 0dB in -24dB..12dB smooth 10ms;
process {
    observe scaled = input * gain(trim);
    output = scaled;
}
analysis {
    level = peak(output);
}
```

Check a settled −18 dBFS sine at +6 dB. Expect −12 dBFS sample peak for a tone that lands on its peak. Change trim under a held signal and inspect the transition separately. Capture an intermediate value with `mud render Sound.mud --tap scaled --out out/scaled.wav`. Add an observation before and after a suspect stage to locate the first divergence.

- **Time and state.** Process runs once per channel per frame. `input` and `other` read the original pair. Each channel has its own state. Save the previous value in a let before writing state. A stateful helper owns separate history at each call site. Compute once and reuse the result when paths must share history. Both arms of `select` execute.
- **Timing.** Use units on time and frequency literals. Derive steps from `samplerate`. Read a delay buffer before advancing it, write once per frame and handle changes of tap position deliberately. A moving read head bends pitch. For a clean jump, crossfade two taps. Bound feedback and test decay after input stops. Declare the host tail separately.
- **Stages.** Use a let for branches and `input |> shape(drive) |> tame` for serial work. For zero added latency, use `bellGain` in a spectral stage to drive minimum-phase filters. Check detector attack separately. Use `mask` or complex outputs for FFT resynthesis. With a unity mask check the recombined signal against dry after latency compensation. Use `peakHz` to locate a partial and `phaseAdvance` to carry it across hops. Read `resolution` and `hop` from the active transform. Check the rendered `latency_samples` at each host rate.
- **Quality.** Compare the fast and high-quality paths on identical input. Drive a high tone and look for folded energy. Test switching during playback and repeat with `--offline` if bounce settings differ. Oversampling changes the internal sample rate. Check envelope times, delay lengths and recurrent models again. A low reported latency says nothing about how fast a detector acquires a note.

**Before tuning CPU**, inspect the compiled path at the session rate. `mud inspect Sound.mud --rate 96000 --block 64 --fields workload` shows the internal rate, latency and one row per transform call. Check repeated stage names, FFT size, hops per second and whether MUD can share a stereo mask. A small focus band still visits every bin. Read [the spectral loop](spectral.md#stereo-spectral-processing) before choosing a window or adding a second detector. For a sample effect, try 1× first and measure what oversampling buys on the same signal. For an instrument, fill the voice pool and check sustained notes and release tails.

Use `language.md` for units, buffers, stateful functions, sidechains, pitch tracking, oversampling and models. Open `spectral.md` for FFT inputs and outputs, per-bin state, hop size, overlap, quality menus and spreading work across callbacks.

## Run a controlled comparison

Use `mud try Sound.mud --expr 'tanh(input)' --compare --bench` before committing to a change. The optional second argument names a local binding, defaulting to output. The trial checks an in-memory edit, compares aligned audio on the same demo or `--input` WAV and times both kernels for 512 callbacks. Add `--automate` for parameter changes. This is a short unpaced comparison. Confirm the selected version with `mud bench Sound.mud --matrix --automate` and save evidence with `--save out/timing.json`.

These commands use the generated effect's `amount` parameter. Use actual IDs and values in physical units. For user audio substitute the original WAV for `out/dry.wav`. WAVs retain their sample rate. Use fresh output directories for audition and captures.

```sh
mkdir -p out
mud generate demo --seconds 4 --out out/dry.wav
mud render Sound.mud --input out/dry.wav --align --set amount=0.5 --out out/wet.wav
mud compare out/dry.wav out/wet.wav --window 0.2..0.6,1..2 --fields windows.gain_db
mud analyze out/wet.wav --fields lufs,true_peak_dbtp,clipped_samples,correlation
mud audition Sound.mud --input out/dry.wav --set amount=0.5 --out out/listen
```

For the untouched gain starter, both windows should measure about −6.02 dB. Its matched A/B should sound almost identical. That is a useful control for the listening method. Change the prediction once you change the DSP.

Open `clip.wav` from the audition folder with your audio tool. Compare attack, body, release and quiet gaps. Read the spectrum, time, levels and change plots for the same material. The automatic clip favors the largest residual. Listen separately at a reported fault, even when the selected clip sounds clean. If audio playback is unavailable, state what you actually measured.

For before/after comparisons use identical notes, tempo, seed, rate, block and input history. Use `--align` once on the processed render to compensate declared latency. Keep raw audio for latency checks. A null test needs sample alignment, matching gain and deterministic state. A large residual can be an intended delay or phase change.

## Choose the smallest experiment that can fail

| Question | Stimulus and measurement | Look for |
|---|---|---|
| Does the control work? | `sweep` one parameter on fixed audio, then automate it in one continuous `render` | Direction, usable range, dead zones and discontinuities |
| Does the tone change with level? | `probe` the same frequencies at several input levels | Gain, harmonics and channel differences at each level |
| Is it stable in mono? | Identical channels, independent stereo noise and an asymmetric source | Mid cancellation, side leakage and frequency-local nulls |
| When does sound arrive? | Short impulse, then silence | Direct path, L/R arrival, reflections, remaining energy and truncation |
| Did a transient break? | Reproduce the attack with preceding audio intact | The first new edge and its sample, channel and time |
| Does it behave under load? | `test`, then `bench` with automation at a small buffer | Faults, bursts, worst callback and missed deadlines |

### Tone, dynamics and nonlinear processing

```sh
mud probe Sound.mud --hz 100,1000,8000 --db -30,-12,-3 --fields rows.left.gain_db,rows.thd_db
mud probe Sound.mud --hz 1000 --db -12 --window 0.003..0.015,0.5..0.58
mud sweep Sound.mud --input out/dry.wav --vary amount=0,0.5,1 --save out/grid.json
mud render Sound.mud --signal sine --freq 1000 --amp 0.5 --seconds 2 --out out/tone.wav
mud harmonics out/tone.wav --freq 1000
```

Compare early and settled gain. Use intervals long enough for at least three cycles of the lowest probe tone. Separate tones reveal THD and THD+N. `--together` tests interaction between tones. Leave headroom for their sum. For time-varying or nonlinear processing, test multiple levels and listen on real material before drawing conclusions from one curve.

For a linear filter, use `mud response Sound.mud --hz 80,1000,8000 --plot out/response.png`. Check cutoff, resonance, phase and group delay. For a dynamic filter, isolate a changed band and an untouched band. Verify both after the same stimulus.

### Stereo and frequency

```sh
mud spectrum out/wet.wav --against out/dry.wav --channel stereo --hz 120,1000,8000 --plot out/stereo.png
mud compare out/dry.wav out/wet.wav --bands 80..250,3000..5000 --fields bands.gain_db
mud analyze out/wet.wav --at 0.5,1.5 --fields points.correlation,dynamics.mono_loss_db
```

For a sustained sound, render past the end of the input. Measure just the tail with `mud spectrum out/wet.wav --window 2..5 --fft 32768 --fields peak_hz,tracks.0.persistence,tracks.0.drift_hz,summary.secondary_dbc`. Inspect the peak list before deciding which partials are unwanted. A vocal harmonic can look like a resonance. Check the clean musical input and a copy with an added peak. Match peak reduction before comparing damage to the clean input. Check a nearby untouched tone separately. For a short attack use `mud spectrogram out/wet.wav --window 0..0.1 --plot out/attack.png`.

Use `--channel stereo` for coherence, phase and mono loss. Check the measured bin frequency. Low coherence makes phase hard to interpret. A full-file correlation score can hide a short cancellation. Narrow the time window, then inspect the mid and side levels. Confirm a left/right swap mirrors the result when the design is symmetric.

### Arrivals, echoes and room decay

```sh
mud render Sound.mud --signal impulse --rate 48000 --seconds 8 --out out/ir.wav
mud decay out/ir.wav --rt60 --fields rt60.left.ms,rt60.right.ms,rt60.broadband.t30_seconds,rt60.broadband.t30_r_squared
mud decay out/ir.wav --rt60 --fields rt60.bands.hz,rt60.bands.t20_seconds
```

Use a clean impulse response. Separate the dry path when measuring wet arrivals. Move the source while keeping the listener fixed. Predict which channel should lead, measure the delay and level differences, then mirror the position. Check whether early arrivals move independently of the late tail. A decay fit alone cannot verify placement.

T20 and T30 extrapolate a 60 dB drop from shorter measured slopes. Read the fit quality. An isolated impulse has no usable decay slope. For a missing fit, check the noise floor and extend the recording if the tail reaches the end. For discrete repeats use `mud decay out/ir.wav --period-ms 250 --start-ms 240` with the actual repeat spacing. For program material use `--tail` on the render and inspect `tail.guard_clipped` when trimming.

### Crackles, pitch jumps and automation

```sh
mud render Sound.mud --input out/dry.wav --align --at 1:amount=0.2 --at 1.4:amount=1 --out out/move.wav
mud spectrogram out/move.wav --plot out/move.png --fields edge
mud compare out/dry.wav out/move.wav --window 0.99..1.01,1.39..1.41
mud listen out/move.wav --offset 0.75 --seconds 1 --out out/transition.wav
```

Render through the event from before the note or phrase. Starting the processor at the fault can erase the state that caused it. Inspect the Edges strip even when the spectrum looks clean. Compare the same sample neighborhood in dry and wet. Natural attacks also produce edges. The strongest detected edge can be elsewhere in the recording.

When the problem is easy to hear and hard to see, use `mud focus out/move.wav --low 3000 --high 7000 --offset 0.8 --seconds 0.6 --out out/transient.wav` to audition one suspect band. Use the same filter on dry. Check the original broadband recording again after the fix.

For tracking problems, capture detector frequency, confidence and correction as separate taps. Test a held note, a glide across a decision boundary, an unvoiced gap and the next onset. Check for a stale pitch during the gap and a jump on reacquisition. Compare the exact requested settings, including extreme values. Replay after changing block size to distinguish a callback boundary from a signal event.

## Play instruments and exercise external inputs

Run this in the instrument starter folder. Use `midiKey(voice)` and `midiVelocity(voice)` for voice state and `c.midiNote(key)` in the editor for held notes. Hold one note while another starts, adjust a control, release both and leave time for the envelope.

```sh
mkdir -p out
mud render Sound.mud --signal silence --seconds 3 --at 0.1:@note60=110 --at 0.4:@note67=90 --at 0.6:amount=0.3 --at 0.9:@note60=0 --at 1.2:@note67=0 --out out/chord.wav
mud analyze out/chord.wav --at 0.05,0.3,0.5,1.1,2.5
```

Verify silence before the first note, pitch, velocity response, overlap and release. Try repeated notes, sustain on and off, and one more note than the voice count. Listen for a stolen voice clicking or a stuck note. The highest literal voice index determines allocation. Velocity falls to zero on release while the key remains available to the tail.

Use `--sample keys.wav` for the file read by `sampleAt`, `--input track.wav` for the audio bus and `--sidechain key.wav` for a separate detector input at the main rate. Test absent, silent and active sidechains. For sample playback check both ends of a short file, a different source rate, replacement and session recall. A user-loaded sample is referenced by path. Bundle a default through `mud.toml` when appropriate.

## Make failures repeatable

```sh
mud check Sound.mud
mud test Sound.mud --out out/stress.wav
mud bench Sound.mud --rate 48000 --block 64 --fields mean_budget_pct,p999_budget_pct,max_budget_pct,deadline_misses
mud bench Sound.mud --rate 48000 --block 64 --automate --fields p999_budget_pct,max_budget_pct,deadline_misses
```

Read the stress case, channel and change frame. Reproduce a suspect case with its reported ID, for example `mud test Sound.mud --replay 48000/31 --out out/replay.wav`. The stress render includes latency. Recheck at the user's rate and block size. For spectral processors, repeat the same two-tone test at 48, 96 and 192 kHz. Compare target gain, neighboring gain and callback time independently. Use explicit `--set` values for heavy modes. `--automate` alternates settings each block and can miss steady loads. Aim for zero `deadline_misses` with room for the rest of the session. On a miss repeat the same run, isolate one cost, then recheck the audio and timings. Flag any remaining misses. A silent benchmark needs a separate stimulus check. The benchmark measures the kernel. Host and GPU performance need separate checks.

Keep a test beside the entry file in `Sound.test.json`. This example checks the starter's gain after automation settles. Adapt its signal, event, expected range and time window to the actual design. Append to existing cases.

```json
[{
  "name": "half-level",
  "signal": "sine",
  "freq": 1000,
  "seconds": 1,
  "at": ["0.25:amount=0.5"],
  "expect": {"faults": [0, 0]},
  "windows": [{
    "start": 0.4, "end": 0.9,
    "bands": [{"hz": [900, 1100], "gain_db": [-6.04, -6.00]}]
  }]
}]
```

Use `mud test Sound.mud --case half-level` to isolate it. Confirm the assertion fails when the behavior is deliberately absent in a scratch copy. Set tolerances from the design and measured variation across rates. Use `audio.md` for band limits, window rules, stress replay, measurement units and null results.

## Build the editor around the interaction

MUDX compiles to a native scene. Put controls, named callbacks and animation in `View.mudx`. Keep audio state in DSP. Choose the window dimensions and visual language for this instrument. The starter demonstrates binding. Replace its layout and artwork as needed.

- Bind a gesture and its readout to the same parameter. Use a headless Drag, Knob, Slider, Toggle, Select or XYPad and draw the surface as children. For fine control check Shift, numeric entry and reset where supported. Use a Choice for discrete host settings.
- Draw a measurement from the signal it represents. A sample display uses `c.clipMin(x)` and `c.clipMax(x)` with normalized positions. A playhead uses a processor observation. A held-key display uses `c.midiNote(key)`. Verify the editor follows host input and automation without taking keyboard focus on ordinary drags.
- Read a bound parameter in physical units with `c.get(c.param)` or normalized with `c.normalized(c.param)`. For a scalar observation declare `level = value(scaled);` in analysis and read `c.signal` from the bound Canvas. Use attack and release for visible motion. Check the meter settles when audio stops.
- Use local components and imports for repeated interactions. `mud new Local.mudx --library` gives editable component source. For geometry, drawing, CSS, presets and sample actions use `views.md`. Use `html.md` for an explicitly requested HTML editor.

### Review the actual pixels

On macOS use WebKit to check several sizes. On Windows and Linux inspect the native editor in a desktop session.

```sh
mud snapshot Sound.mud --input out/dry.wav --time 1.5 --history 1 --canvas --sizes 640x400,960x600 --out out/layouts
```

Use the intended sizes. Open the PNGs. Inspect labels, units, maximum text widths, contrast, hit areas, clipping and alignment. Check idle, playing and extreme values. Read `layouts.issues` for hints. A clean layout report can miss a blank custom layer. Verify the important control changes the sound and its displayed value follows host edits.

For GPU work use a local WGSL Shader. Feed audio through `u.input`, `u.output` or `u.delta` and per-frame controls through `c.uniform` and `u.custom`. For feedback use the previous frame and elapsed time. Check resize and restart clear stale history. WebKit can display a fallback fill for Metal or unavailable WebGPU. Confirm the actual shader in a built native editor.

## Verify the deliverable

Build on the current machine with `mud build Sound.mud`. Run `mud validate Sound.mud --editor` in a desktop session. Use native MUDX and WGSL for portable projects.

| Host | Local products | Check |
| --- | --- | --- |
| macOS, Apple Silicon or Intel | AU, VST3, app | Audio, state, bypass, gestures, editor reopening |
| Windows x64 | VST3, standalone | Audio, latency, editor reopening, Vulkan shaders |
| Linux x64 or ARM64 | VST3, standalone | Audio, latency, editor reopening, Vulkan shaders |

On Mac use `--universal` for both architectures. Local `--target` builds require the target SDK. `--all` requires a Mac with all three cross toolchains. For requested GitHub Actions builds use `mud ci build Sound.mud` from a clean, pushed project with the workflow enabled. For an installer use `mud package Sound.mud`. See `mud find signing` for publisher credentials and notarization.

For a DAW build on macOS, run from the project directory. Use a fresh capture directory on every pass.

```sh
mud build Sound.mud
mud validate Sound.mud --editor --capture out/native
mud rehearse Sound.mud --capture out/motion --at 0.3 --duration 1 --fps 60
```

Build again after changing DSP, view or assets. Inspect both native captures. Check audio error, bypass, state recall, opening, gesture and reopening results. Investigate a skipped gesture on an interactive editor. A packaged host check does not establish behavior in a particular DAW. Only claim direct DAW verification if you ran it there.

For a repeatable gesture on the effect starter, save this array as `actions.json` and add `--script actions.json` to the rehearsal command. Target the bound parameter ID. Use absolute seconds and keep all actions inside the recording. The first assertion checks the actual drag. The second checks a host edit.

```json
[
  {"type":"drag","target":"amount","at":0.4,"dy":45,"duration":0.25},
  {"type":"expect","id":"amount","at":0.7,"value":0.75},
  {"type":"set","id":"amount","at":0.8,"value":0.5},
  {"type":"expect","id":"amount","at":0.9,"value":0.5}
]
```

Inspect frames before, during and after the drag. Listen to `audio.wav`. For instruments include note-on and note-off in the same sequence. For an existing visual baseline use `--baseline` on a deterministic replay. Inspect discrepancies before changing tolerances.

For a requested browser player on macOS or Linux, build with `mud web Sound.mud --out out/play.html` and check `mud validate Sound.mud --web out/play.html` with Node.js. On Mac add `--play` to exercise the player. Match tempo at build and validation. See `products.md` for host captures, web tests and transport scripts.

## When the evidence disagrees

| Symptom | Next check |
|---|---|
| The meter moves but the sound stays dry | Verify the ID with `inspect`, compare two extreme renders and tap the wet path before the mix. Check host bypass and preset state. |
| The instrument renders silence | Check for `"midi": true` in `mud inspect Sound.mud --json`, send a nonzero note velocity, inspect the voice envelope and confirm a sample is loaded if required. |
| A stereo effect vanishes in mono | Render identical channels, then independent channels. Inspect side energy and phase where both channels have measurable power. |
| A test passes but playback clicks | Repeat with the same host rate, block length, automation and preceding signal. Check a continuous transition and callback deadlines independently. |
| A preview works but a native layer is blank | Rebuild, verify the loaded bundle, inspect one native frame with known input and check the shader's live signal and uniforms. |
| A render sounds better only when louder | Compare the matched pair first. Check raw true peak separately. Never use the matched file to infer headroom. |

Deliver only the requested products. Keep source and repeatable tests together. Identify the exact artifact and any meaningful limitation. Install into a DAW or publish only when requested.
