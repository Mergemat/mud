---
name: mud
description: Build, edit, measure and package audio effects with the MUD CLI. Use for MUD plugin ideas, .mud processors, .mudx editors, audio comparisons and AU or VST3 validation.
---

# MUD

Work in the plugin folder with the installed `mud` CLI. If the user sent only a link, ask what they want to hear. For a loose brief, pick a specific sound and a way to tell whether it worked.

For a new task, check `mud --version`. Use `mud update --check` to compare with the release when online. Keep a project’s pinned version.

## Start or edit

- New plugin in an empty folder → `mud init`. From a parent folder → `mud init Glow`, then `cd Glow`. Use the requested plugin name. Set the DAW maker in `mud.toml`.
- Existing plugin → `mud inspect Sound.mud`. Substitute the actual entry throughout. Keep the plugin code, parameter IDs and choice values stable so sessions recall correctly. Use `mud affected Sound.mud amount` before changing a binding.
- Look up one concept with `mud guide TERM`. Use `mud describe COMMAND` for flags or `mud describe COMMAND FIELD` for result paths. Read the summary first. Use `--fields` for a reading, `--plot` for a figure and `--save report.json` for large results. `--full` can print millions of values.

## Sound

`Sound.mud` owns the audio path, automation and measurements. The processor keeps running when the editor closes. The starter binds `amount` in both files. Update the bindings together when replacing it.

- Sample math → `mud guide syntax`. Each channel owns its state. A stateful helper gets independent memory per call site. Share a result with `let`.
- Echo → `mud guide feedback`. Read before writing the delay buffer. Declare the tail and check the loudest feedback setting.
- Nonlinear drive → `mud guide oversampling`. Compare harmonics at the same input level. Check that a quality change keeps reported latency fixed.
- FFT mixed with sample processing → `mud guide stages`. Use `mud guide spectral-quality` for window and rate controls. Use `--align` for dry/wet comparisons.
- To isolate an internal stage, add `observe wet = signal;` in `process` and render with `--tap wet`.

## Check the sound

After a DSP edit, run `mud check Sound.mud` and `mud test Sound.mud`. A stress pass checks stability. Add a case in `Sound.test.json` for the musical claim with `mud guide tests`.

```sh
mud audition Sound.mud --out out/pass1
mud analyze out/pass1/wet.wav --fields lufs,true_peak_dbtp,clipped_samples
```

Use a fresh directory per pass. Add `--input track.wav` to audition the user's audio. Compare the same passage and settings. Listen to `clip.wav` for dry then loudness-matched wet if the client supports audio. Inspect the original wet levels for clipping.

| Question | Check |
| --- | --- |
| Less harsh, still airy? | Open `change.png`. Use `mud guide band-test` to bound the harsh band and the air band separately. |
| Do repeats get darker? | Render an impulse with `--tail`, then use `mud guide decay` to compare successive periods at the delay time. |
| Is the attack intact? | Inspect `time.png` and compare attack and sustain windows with `mud guide assertions`. |
| Does the bass cancel in mono? | Inspect `spectrum.png` and use `mud guide stereo-spectrum` for phase and mono loss. |
| Can it meet the callback deadline? | Run `mud bench Sound.mud --rate 48000 --block 128 --automate` at the most expensive setting. Check deadline misses and the high percentiles. |

## Editor

`View.mudx` compiles to a native scene. Use named functions and typed props. Generate the project API with `mud ui Sound.mud --out MUD.d.ts`.

- Bind gestures to `params.id` for host automation. Children draw the control. See `mud guide headless` for input and `mud guide canvas` for drawing and simulation.
- For reactive graphics declare measurements in the processor's `analysis` block. Read `analysis.name` in the view. Use `mud guide meter` for a binding or `mud guide signal` for raw plot data.
- Open the PNG from `mud snapshot Sound.mud --time 2 --out out/view.png`. Check text and hit areas at the smallest size. Compare frames at different parameter values or audio times.
- For native shaders and interaction use `mud rehearse Sound.mud --build --duration 1 --fps 30 --capture out/take` on macOS. Inspect several frames. Web previews can substitute a fallback fill for GPU content.

## Deliver the requested format

- Browser player → `mud web Sound.mud --out out/play.html`, then `mud validate Sound.mud --web out/play.html --play` on macOS.
- DAW → run `mud build Sound.mud` then `mud validate Sound.mud --editor --capture out/native`. Inspect both packaged editor PNGs. Installation is a separate user request.

Link the requested artifact and the most useful evidence. Distinguish what you heard, measured and tested in a host.
