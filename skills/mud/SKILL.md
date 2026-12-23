---
name: mud
description: Build and review audio plugins with MUD (the `mud` CLI). Write DSP in .mud and the native editor in .mudx. Audition a matched pair with "mud render audition", listen at the source rate and inspect the spectrogram. Test several settings with "mud analyze sweep" and write custom checks in `measure` blocks. Build and validate the plugin in its host format. Use for audio effects, MIDI instruments, samplers, generators, analyzers, WAV analysis, VST3, Audio Units, standalone apps and mud.omarov.sh.
---

# MUD

**Checking a sound?** Use only MUD for audio generation, processing, analysis and verification. No Python or external audio tools. Play the WAV through your audio tool at the original sample rate. Open the plots with your image tool. For a plugin and a recording, one audition gives you the listening pair, the raw signals, measurements and plots.

```sh
mud render audition Sound.mud --input take.wav --out out/ab
mud analyze spectrogram out/ab/dry.wav --against out/ab/wet.wav --channel stereo --diff --plot out/ab/pair.png
```

Use a fresh directory per take. Omit `--input` for the demo. Listen to `clip.wav`, dry then level-matched wet. Open `pair.png` beside `change.png`. The first shows which frequencies grew or faded. The second includes what you hear if you subtract the waveforms. A short delay can dominate that subtraction while leaving the magnitude almost unchanged.

**Already have the WAVs?** Use them directly in `mud analyze compare a.wav b.wav` and in the spectrogram command. For a single recording drop `--against` and `--diff`. If the user picked a passage, go there first. Audition picks the largest residual, which can be somewhere else.

**Building a plugin?** `mud init Orbit` creates a gain effect. Use `--kind instrument` for a synth or sampler, `--kind generator` for a free-running source or `--kind analyzer` for an audio analyzer. In an empty project use `mud init .`. In an existing one follow `mud.toml`, the plugin declaration and its `view` path. Commands below run from the project directory with `Sound.mud` as the entry.

```sh
mud check Sound.mud
mud inspect Sound.mud --fields kind,params.id,params.default,workload
mud render audition Sound.mud --set amount=0.5 --out out/half
```

The gain starter halves the samples at this setting. Expect −6.02 dB on the raw pair and almost no audible difference after matching. Substitute the project's own controls. For an instrument, send MIDI over silence. For a running source, capture its output directly.

`mud lang` shows the same control in sample and spectral processors. Ask for related signatures together with `mud lang describe envelope compressorGain gain`. Use `mud search --docs "Voice banks and bounded iteration"` for a voice loop or `mud describe analyze probe` for an experiment's flags and output fields.

## The loop

1. **Keep a reference.** Save the phrase that exposes the problem, including the lead-in. Keep the source rate, block size, tempo, control moves, MIDI and random seed with it. On a new effect keep dry audio. On an instrument keep a performance you can play back after edits.
2. **Edit the signal path.** Follow one audible gesture from its host parameter through the processor to the output. Use `observe` at the branch you need to hear. `mud check` checks the entry and dependencies. `mud explain` shows how often each stage runs and where it owns history.
3. **Exercise the change.** Put related settings into one `analyze sweep`, tones and levels into one `analyze probe`, or regions of one performance into `--window`. A `measure` block can run a whole experiment with the processor compiled once. Keep the raw render for follow-up questions.
4. **Review the same moment.** Listen at matched loudness, inspect the spectrogram and measure at the original level. Compare the intended change with something that ought to survive it. For a de-esser that could be a loud S, the breath after it and a bright vowel at the same level. Check the editor on the gesture that made the sound.
5. **Keep the fix.** Put the distinguishing case in the project's tests. Replay it after tuning, check the live callback budget and build the requested product. Validate the build you hand over. Keep working audio, plots and reports in `out/`.

**Trying a different algorithm?** `mud try Sound.mud --expr 'tanh(input)' --compare --bench` compares a candidate output against the current one in memory. Add a binding name after the filename to change a single stage, or `--input take.wav` for the user's signal. The short benchmark runs 512 unpaced callbacks. Use `mud edit Sound.mud NAME --expr EXPR` for a source preview and `--apply` to write a checked edit. Look up uses with `mud references Sound.mud NAME` before changing a public control.

**Chasing a click?** Render through the transition. Starting a fresh processor at the reported time empties the delay lines and loses the detector history. Use the same event twice, once at the original block size and once at a different size. If the click moves to a different block boundary, inspect control updates and resets. If it follows a particular note, trace that voice.

## From a control to a sound

`Sound.mud` owns parameters, state and audio. `View.mudx` binds to them. The processor has to work with the editor closed. In `mud.toml` set the product's `vendor`, `version` and `kind`. Keep the generated four-character plugin code when editing. Give a different product its own code. Released parameter IDs, ranges, mappings and numeric choice values are part of the session format. Change the display label to rename a control in the host.

Here is a complete stereo-linked compressor and its editor. Use the name and code from `mud init Link` in the first line. The louder channel drives both gains. The detector keeps running at zero Mix so that turning the wet path back up reveals the current envelope.

```mud
plugin Link "Lnk7" {
    view "View.mudx";
    param threshold "Threshold": dB = -18dB in -48dB..0dB smooth 10ms;
    param mix "Mix": Float = 1 in 0..1 smooth 15ms;
    process {
        let key = max(abs(input), abs(other));
        observe reduction = compressorGain(key, threshold, 4, 5ms, 80ms);
        let wet = input * reduction;
        output = lerp(input, wet, mix);
    }
    analysis {
        applied = value(reduction);
        level = peak(output);
    }
}
```

```mudx
import { Dial } from "mud/ui";

export default function View() {
    return <Panel width={360} height={152}>
        <Text x={16} y={12} width={96} height={20}>Threshold</Text>
        <Dial x={24} y={38} width={72} height={72} bind={params.threshold} />
        <Value x={16} y={118} width={96} height={20} bind={params.threshold} />
        <Text x={128} y={12} width={80} height={20}>Mix</Text>
        <Dial x={128} y={38} width={72} height={72} bind={params.mix} />
        <Value x={128} y={118} width={80} height={20} bind={params.mix} />
        <Text x={224} y={36} width={112} height={20}>Output</Text>
        <Readout x={224} y={62} width={112} height={28} source={analysis.level} />
    </Panel>
}
```

Check the attack and body in a single run. The first window contains five cycles. The second samples the settled gain. Then check the range of Mix at a fixed input level.

```sh
mud check Sound.mud
mud analyze probe Sound.mud --hz 1000 --db -30,-6 --window 0.001..0.006,0.4..0.5 --fields rows.left.gain_db,rows.right.gain_db
mud analyze probe Sound.mud --hz 1000 --db -6 --vary mix=0,0.5,1 --fields rows.left.gain_db
mud render Sound.mud --signal stereo-noise --tap reduction --out out/gain.wav
mud analyze out/gain.wav --expr 'input - other' --fields peak
```

At the defaults the quiet tone passes unchanged. The louder tone loses about 1.6 dB in the attack window and 8.35 dB once settled. At half Mix its settled gain is about −3.21 dB. `lerp` blends amplitudes. Averaging the two dB values would predict a different sound.

The mono tone alone can't reveal an unlinked detector. With independent noise on the channels, the gain tap should still cancel left minus right. Unity in this file means no attenuation. A full-scale warning on that control signal says nothing about clipping in the music. Listen to the output for pumping and check whether a loud hit on one side shifts the image.

## Sample processing

`process` runs once per channel per internal frame. `input` and `other` read the original pair, even after a local branch has changed one side. They coincide in mono. Each channel owns its state. Use `input |> highpass(80Hz, 0.707) |> tanh` for a chain. Bind the result with `let` where it splits. Arithmetic binds before the pipe.

- **History.** `state previous = 0;` lives across frames. Save `let old = previous;` before `previous = input;` to keep the prior value. Assignments take effect immediately. A helper with state gets fresh history at each call site. Two calls to a filter with the same arguments can cost two filters. Reuse one binding for the meter, mix and output. Both arms of `select` run, so a silent branch can still advance its oscillator.
- **Units.** Declare `param cutoff "Cutoff": Hz = 1200Hz in 30Hz..18000Hz log smooth 8ms;`. Send `--set cutoff=3000` from the CLI. Use `gain(trim)` for a dB parameter, `cutoff / samplerate` for cycles per internal sample and `sin(tau * phasor(rate))` for a sine at a frequency in Hz. A time constant `t` gives a one-pole coefficient of `1 - exp(-1 / (samplerate * t))`.
- **Switches.** `param mode: Choice = Clean { Clean=0, Driven=1 };` gives the host a menu. DSP sees the selected number. Use a short ramp or crossfade where an instantaneous switch changes the waveform. A sweep starts a fresh processor for each setting. Use a continuous render with `--at` to hear the switch itself.
- **Stages.** Put related state, buffers and typed functions in a file such as `dsp/Detector.mud`. Inside the plugin use `include "dsp/Detector.mud";`. The file contributes declarations in the same scope. Pass controls into functions and keep the routing visible in the entry. Use `mud explain Sound.mud --symbol wet` to trace a binding.
- **External inputs.** `--input` feeds the main bus, `--sidechain` an independent key and `--sample` the file read by the sample functions. A MIDI-controlled audio effect keeps its audio input. Exercise an absent, silent and active key. A main signal leaking into an allegedly silent detector is easy to hear on sustained material.

### Echoes and feedback

For a 250 ms echo declare `buffer line = 1s;` and `tail 4s;` in the plugin. The following path replaces the gain starter's process block. Keep `amount` as the wet mix.

```mud
process {
    let repeat = read(line, 250ms);
    let returnSignal = lowpass(repeat, 4200Hz, 0.707);
    write(line, input + 0.55 * returnSignal);
    output = lerp(input, repeat, amount);
}
```

```sh
mud render Sound.mud --signal impulse --rate 48000 --seconds 4 --set amount=1 --out out/returns.wav
mud analyze decay out/returns.wav --period-ms 250 --start-ms 240 --plot out/returns.png
```

The first wet return falls at frame 12000. The filter colors later returns. Check spacing, level and how the high end falls away. Listen after the input stops with feedback near its limit. A tail declaration tells the host how long to keep processing. Extend the test render separately with `--tail`.

Read all taps before advancing each line once. A moving tap bends pitch. For a clean jump crossfade two fixed taps. For tempo sync, a dotted eighth is `beat * 0.75`. Size the line for the slowest tempo and longest division. Test a tempo step with `--bpm 96 --at 1:@bpm=120 --at 2:@bpm=off`. The fallback is 120 BPM, so use `hasTempo` to distinguish the last two states.

Declare `latency 240;` only if you have already delayed the signal by 240 host samples for lookahead. Align the dry branch too. Leave musical delays and predelay audible. Use an unaligned impulse for arrival time and a compensated pair for waveform comparisons.

## Spectral work

One call to a named `spectral` stage collects the stereo pair, captures the controls once per hop and visits every bin. Start a resynthesis path at unity. A dry null checks alignment, routing, reconstruction and the mix before any detector changes a bin. Save this as a separate `Probe.mud` in a scratch folder.

```mud
plugin Probe "Prb1" {
    param amount: Float = 1 in 0..1 smooth 15ms;
    spectral scale 2048 overlap 4 {
        mask = amount;
    }
    process {
        let wet = input |> scale;
        observe residue = input - wet;
        output = wet;
    }
}
```

```sh
mud explain Probe.mud --symbol scale
mud render Probe.mud --signal stereo-noise --rate 48000 --align --tap residue --out out/null.wav
mud analyze out/null.wav --fields peak
```

Expect a transform every 512 frames, 1024 samples of reported latency and a residual near roundoff. MUD aligns the dry branch for subtraction. The one binding shares the transform with the tap. Calling `scale` again for the tap creates another stereo stream.

**Picking the path.** Use `mask` for linear bin gains with resynthesis, `realOut` and `imagOut` for phase work, or `bellGain` to steer minimum-phase filters on the live signal. A bell stage passes the first sample immediately. Its detector still takes time to hear a note. Check the attack separately. At 48 kHz a 2048-point window spaces bins about 23.44 Hz apart. More overlap updates the detector sooner. A longer window separates closer tones.

**Following a peak.** Work in `frequency`, `resolution` and `hop` from the active transform. Keep per-bin state inside the stage. Use `peakHz` for a partial between bin centers. Link the pair with the same decision from `magnitude` and `otherMagnitude` when preserving the image matters. Watch a glide cross a bin boundary and a quiet note follow a loud one. Compare reduction on the problem partial with change at a nearby clean harmonic.

**Checking cost.** `mud inspect Sound.mud --rate 96000 --block 64 --fields workload` shows the active rate, stages, transforms, spread and mask sharing. A narrow focus band still visits every bin. Look for duplicate calls before shrinking windows. Check live and `--offline` paths separately, including a quality change under load. Oversampling also changes the clock of recurrent models and unscaled sample counters.

## Instruments and samples

`mud init Keys --kind instrument` gives a four-voice oscillator example. Run this inside it. The two notes overlap, the keys go up with sustain down, then the pedal releases both voices.

```sh
mud render Sound.mud --signal silence --seconds 3 --at 0.1:@note60=110 --at 0.4:@note67=90 --at 0.6:@cc64=127 --at 0.8:@note60=0 --at 1:@note67=0 --at 1.4:@cc64=0 --out out/phrase.wav
mud analyze out/phrase.wav --at 0.05,0.25,0.5,1.2,2.5 --fields points.rms_dbfs
```

Listen for the attack of the second note over the first, pedal noise, a suddenly shortened release and anything still sounding after the tails. Repeat the same pitch at the same velocity both with and without a gap. An identical note-on while held can leave `midiKey` and `midiVelocity` unchanged. An envelope triggered only by a change in those values can miss the strike. Check the audible attack with the intended host event sequence, including pedal down.

- **Voices.** `midiKey(i)` holds the last pitch after `midiVelocity(i)` drops to zero. Let the envelope and oscillator finish. Use `state voice[8] = { level: 0, key: 0 };` with `for i in 0..8` for eight independent histories. The highest referenced slot sets the pool size. Try a ninth note while the oldest is loud, release it and listen as a still-held key returns. Check summed headroom with a full chord.
- **Expression.** Send `--at 0:@note60/2=100 --at 0.4:@bend/2=4096 --at 0.8:@note60/2=0`. Keep a note held on channel 1 as a control. Use `midiBend(i)` with the controller's bend range, `midiSlide(i)` for CC74 and `midiPressure(i)` for channel pressure. A keyboard display can read `c.midiNote(key)`. A sounding release needs a voice envelope from DSP.
- **Samples.** A replaceable clip uses `sampleAt(position)` and `sampleDuration()` in ms. Advance the position from elapsed time. At a wrap, seek or reversal supply the signed playback ratio with `sampleAt(position, speed)`. Check both ends of a short clip at a different source rate. For multisamples use `samples` in the manifest and `sampleVoice(midiKey(i), elapsed)` per voice. Play across a root boundary and retrigger during release.
- **Recall.** A bundled default goes in `mud.toml`. A user-loaded clip is referenced by path in the session. Reopen the project and exercise replacement and clearing. Saving a user preset collects the clip beside the preset. Keep the pair together.

## Hearing and measuring a change

Use the original WAV with the client's audio input. For a long passage extract matching intervals at the source rate. For a client that requires PCM16 add `--preview` and check the reported gain. Never downsample for listening. Keep audio bytes out of text. If playback is unavailable, say which measurements and plots you could check.

```sh
mud render listen out/ab/dry.wav --offset 0.8 --seconds 1.2 --out out/a.wav
mud render listen out/ab/matched.wav --offset 0.8 --seconds 1.2 --out out/b.wav
mud analyze out/ab/wet.wav --fields lufs,true_peak_dbtp,clipped_samples,correlation
mud analyze compare out/ab/dry.wav out/ab/wet.wav --window 0.8..0.9,1..1.4,1.5..2 --bands 80..250,3000..7000 --save out/regions.json
```

Use intervals inside your recording. `analyze probe --window` plays continuously through the intervals. `analyze --plugin` starts fresh inside each window. To preserve a detector's history on recorded material, render once and measure windows of the resulting WAV.

Keep the same dry signal and noise seed between passes. Audition compensates declared latency. For separate `mud render` commands use `--align` once. If an instrument has no meaningful dry signal, compare the previous and current performances with `mud analyze compare old.wav new.wav --match out/matched.wav`. Listen to the release and gaps as well as the loudest note.

| Sound question | Native experiment | What distinguishes a good result |
| --- | --- | --- |
| Does the filter hit the right corner? | `mud analyze response Sound.mud --hz 100,1000,8000 --plot out/curve.png` | Check gain, phase and group delay on either side of the corner. A level-sensitive filter needs a probe at several amplitudes. |
| Is the extra brightness musical? | `mud analyze harmonics out/tone.wav --freq 1000` on a steady sine, then a higher tone at the same drive | Inspect the harmonics and energy between them. Repeat with a higher quality setting to separate folding from intentional drive. |
| Does a pitch shifter wobble? | `mud analyze out/note.wav --freq 440` with the expected output pitch | Compare cycle error, modulation and interharmonic energy on the held part. Inspect the onset and note change separately. |
| Does the stereo image collapse? | `mud analyze spectrum out/wet.wav --channel stereo --hz 120,1000,8000 --plot out/stereo.png` | Look at phase where coherence is high. Narrow the time range around a mono dip. Test identical channels and a hard-panned transient. |
| Is the reverb tail ringing? | `mud analyze decay out/ir.wav --rt60` and `mud analyze spectrum out/ir.wav --window 1..3 --fft 32768` | Separate arrivals from the decay fit. Check fit quality and persistent partials. Extend a truncated tail before judging it. |
| Is there a click at a control move? | `mud analyze spectrogram out/move.wav --window 0.8..1.2 --plot out/move.png --fields edge` | Compare the reported time and channel against dry and the control event. A consonant can also light up the Edges strip. |

**Localize the difference.** Replot the source pair with `--window 0.8..1.2 --band 2000..8000 --db=-90..-10`. Orange marks stronger magnitude in the second file, blue weaker. `mud render focus out/ab/wet.wav --low 3000 --high 7000 --offset 0.8 --seconds 0.4 --out out/band.wav` lets you hear the suspect band. Apply the same isolation to dry. Check the broadband pair again after the edit.

**Separate the cause from the symptom.** For a pitch correction jump, tap pitch, confidence and correction in turn. `pitchHz` can hold its last estimate through a gap. Gate correction on `pitchConfidence()` and listen at reacquisition. For a detector that also dulls the clean phrase, match the amount of reduction on the problem signal before comparing collateral changes. For an unexpectedly loud tail, trace the signal going back into the delay.

**Compare settings across recordings.** For the compressor, `mud analyze sweep Sound.mud --input take.wav --signal pink --vary threshold=-30,-18,-6 --vary mix=0.5,1 --clips out/pairs --save out/grid.json` runs six settings per source. Read the extremes in the summary and open the corresponding matched clips together. Use `--presets bank.json` in place of the grid for a factory bank. The first clip index identifies the source and the second identifies the setting, both starting at 1.

### Custom measurements

`mud analyze out/wet.wav --expr 'input - other'` measures a sample formula. A `measure` program can generate signals, render, slice, filter, find peaks and fit a model in one run. For the compressor, save this as `Checks.mud`. Each input level gets one continuous performance. The early and late readings share the same detector history.

```mud
measure {
    for i in 0..3 {
        let a = at(list(0.03125, 0.125, 0.5), i);
        let x = sine(1000Hz, 600ms, a);
        let y = x |> render(64);
        let first = y |> slice(1ms, 6ms) |> samples |> rms;
        let late = y |> slice(400ms, 500ms) |> samples |> rms;
        let ref = x |> slice(400ms, 500ms) |> samples |> rms;
        report peak_dbfs = db(a);
        report gain_db = db(late / ref);
        report attack_db = db(first / late);
    }
}
```

```sh
mud check Checks.mud
mud analyze Checks.mud --plugin Sound.mud --fields values --expect metrics.gain_db.min=-9..-7.5
```

`attack_db` here is the early level relative to the settled level. It should be near zero below threshold and about +6.86 dB for the loudest tone. The five-cycle early window keeps the tone itself from biasing the result. To measure recordings pass `--input take.wav` and use `read(0)`. For a bank of clips iterate `0..inputCount`. For one held note use `periodic` with the expected pitch. For a moving partial isolate it before using `instantHz`.

`mud lang list --context measure` lists the offline operations. `mud search --docs "Custom checks"` gives a simpler single-render check. For bounded reads on a long recording use `mud search --docs "Long recordings"`. Save the complete result with `--save out/checks.json` and select the values that answer the question with `--fields`. A missing or undefined metric fails an expectation.

## Tests and live playback

Save the following case beside the compressor as `Sound.test.json`, or append the object to an existing suite. Mix starts fully wet and moves to dry at half a second. Both windows have to pass in the same performance.

```json
[{
  "name": "mix returns to dry",
  "signal": "sine", "freq": 1000, "amp": 0.5, "seconds": 1,
  "set": ["threshold=-18", "mix=1"], "at": ["0.5:mix=0"],
  "expect": {"faults": [0, 0]},
  "windows": [
    {"start": 0.2, "end": 0.4, "bands": [{"hz": [900, 1100], "gain_db": [-9, -7.5]}]},
    {"start": 0.7, "end": 0.9, "bands": [{"hz": [900, 1100], "gain_db": [-0.03, 0.03]}]}
  ]
}]
```

```sh
mud test Sound.mud --case "mix returns to dry"
mud test Sound.mud --out out/stress.wav
mud bench Sound.mud --rate 48000 --block 64 --fields p999_budget_pct,max_budget_pct,deadline_misses
mud bench Sound.mud --rate 48000 --block 64 --automate --fields p999_budget_pct,max_budget_pct,deadline_misses
```

A disconnected Mix that leaves the wet path on passes the first window and fails the second at about −8.33 dB. Choose bounds from the intended response. For the stock gain starter see `mud search --docs "Make failures repeatable"`. Where a click is the defect, include the control transition in a separate check. The settled intervals here deliberately exclude it.

**Reproduce a stress failure.** Use its reported case ID, e.g. `mud test Sound.mud --replay 48000/31 --out out/replay.wav`. The worst-peak render includes latency. Check the peak channel, change frame and settings, then listen around the fault. If the run reports silence, verify the actual MIDI, key input or sample path. A finite silent output can pass numerical checks.

**Measure live cost.** A 64-frame buffer at 48 kHz gives the whole host graph 1.33 ms. Look at the worst callback and deadline misses as well as the mean. Fix the most expensive live choices with `--set`. Automation may visit them too briefly to show the steady cost. Use `--matrix` to cover common rates and small buffers. On macOS late wakeups count toward deadline misses. Compare `kernel_deadline_misses` and repeat with `--unpaced` to isolate processing cost. Preserve the original timing result when reporting a miss.

After optimizing, play back the same material through both versions. Changing the update rate can change an attack, moving work between voices can couple envelopes, and a faster path can simply be silent. Check the effect of the change on sound alongside the cost.

## Editors and gestures

MUDX compiles a native scene. `Panel` defines design coordinates. Child positions are local. For a second layout put `compactWidth` and `compactHeight` on the panel and move entire groups with `compactX` and `compactY`. Keep a gesture, its face and its readout together so the hit area follows the drawing.

- **Controls.** A `Drag`, `Knob`, `Slider` or `XYPad` handles input. Draw its face as children. Use `Select` for a Choice and `Toggle` for two endpoints. Bind the readout to the same ID. Check Shift for fine moves, numeric entry and reset on the controls that support them. Change the value from the host too.
- **Drawing.** In a named `function paint(c: Canvas2D)` use `c.get(c.param)` for physical values and `c.normalized(c.param)` for dial geometry. A `Canvas` inside a knob needs its own binding. For a shared component pass a `Param` prop and import it from a local `.mudx` file. `mud new Library.mudx --library` gives editable source for the bundled controls.
- **Meters.** The compressor exposes `analysis.applied` from the gain tap. It reads 1 at rest. Show it as a ratio or convert to dB of reduction and label it accordingly. Use `peak(output)` for the actual output level. For an EQ, bind spectra of input and output to the same frequency scale. Check that motion follows real audio and settles when playback stops.
- **Samples and presets.** Draw a waveform with `c.clipMin(x)` and `c.clipMax(x)` at normalized positions and drive the playhead from an observation. For a factory bank add `presets = "bank.json"` in the manifest. Each entry has a `name` and a `set` object in physical units. Recall returns omitted controls to defaults. Check host automation after changing presets.
- **GPU work.** Feed a WGSL shader from `u.input`, `u.output` or `u.delta` and pass controls through `c.uniform`. For a feedback layer inspect a restart and a resize. A WebKit preview can use a fallback fill. Inspect the built native layer on the target GPU.

On macOS check several layouts together. For the compressor use the sizes below. Open the PNGs at normal viewing size and inspect the smallest labels, extreme readouts, overlap and clipping. Check idle and active states. A layout report can miss a blank drawing layer. Save the gesture sequence below as `actions.json` before the rehearsal.

```sh
mud snapshot Sound.mud --time 1 --canvas --sizes 360x152,720x304 --out out/layout
mud build Sound.mud
mud validate Sound.mud --editor --capture out/native
mud rehearse Sound.mud --capture out/motion --at 0.3 --duration 1 --fps 30 --script actions.json
```

The first event exercises the gesture. The second checks its resulting value. The last pair sends a host edit and reads it back.

```json
[
  {"type":"drag","target":"mix","at":0.4,"dy":45,"duration":0.25},
  {"type":"expect","id":"mix","at":0.7,"value":0.75},
  {"type":"set","id":"mix","at":0.8,"value":0.5},
  {"type":"expect","id":"mix","at":0.9,"value":0.5}
]
```

Use a fresh capture directory. Inspect the frames around the gesture, the recorded parameter values and `audio.wav`. For a repeatable visual comparison use `--baseline` with the prior take. Check that the controls survive closing and reopening the native editor.

## Delivery

`mud doctor` shows the local SDK and build dependencies. `mud build Sound.mud` writes a VST3 and standalone product in `dist/` and an AU on macOS. Rebuild after changing the processor, editor, assets or metadata. Validate against the same output directory. On Windows and Linux run `mud validate Sound.mud --editor` in a desktop session. On Mac check both bundles, including state recall, latency, bypass, gestures and reopening. A skipped gesture on an interactive editor deserves investigation.

For a browser player on macOS or Linux run `mud web Sound.mud --out out/play.html`, then `mud validate Sound.mud --web out/play.html`. Supply the same tempo to both. On Mac add `--play` to exercise playback, bypass and export. A player can have a native MUDX editor. Use an HTML view when the project calls for one.

For both Mac architectures build with `--universal`. A cross-target build needs the corresponding SDK and toolchain. For an installer use `mud package Sound.mud`. Distinguish a local host check from a session actually played in the user's DAW. Hand over the requested artifacts, identify any remaining audio or host issues, and install or publish only on request.

## Traps

| Symptom | Check |
| --- | --- |
| Changing the control moves the display but leaves the sound alone | Sweep its public ID on fixed input. Tap the branch before the mix. Check preset state and bypass in the built product. |
| Gain looks right but the transient disappears | Compare the first cycles with the settled body. A full-file average can hide the loss. |
| A transition is clean when replayed alone | Start before the earlier event that filled the line, opened the gate or stole the voice. Inspect both sides of the boundary. |
| Silence produces a pitch or a narrow peak | Read confidence and level. Hold or clear the display deliberately when the signal drops below the detector's range. |
| A measured change is null | Check the gate, window duration and number of cycles. Inspect both inputs before assuming zero change. |
| A timing test passes while the DAW crackles | Reproduce the rate, block, active voices and quality changes. Check real-time wakeups and the host with the editor open and closed. |
| A new build looks identical to the old one | Check the last command's exit status, product path, code and loaded copy. A failed build can leave the previous artifact on disk. |

## Look up, don't guess

`mud search WORDS` searches commands, symbols and reference topics. `mud describe COMMAND` gives flags, a working invocation and result fields. `mud search analyze spectrum coherence` finds exact field paths. `mud lang describe NAME` gives a typed signature and example. `mud search --docs TOPIC` opens the closest section. `mud guide` prints the standalone [technical reference](references/reference.md).

- [Project setup](references/start.md) for installation, updates and a first build.
- [DSP language](references/language.md) for unit rules, modules, voice banks, models and bus restrictions.
- [Spectral processing](references/spectral.md) for phase propagation, window menus and scheduling.
- [Audio measurements](references/audio.md) for estimator details, fitting, custom stimuli and assertions.
- [MUDX](references/views.md) for drawing APIs, assets, bindings and shaders.
- [HTML editors](references/html.md) for browser bindings, subscriptions and replay.
- [Products](references/products.md) for native captures, the web transport, cross-compilation and signing.
