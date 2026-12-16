---
name: wave
description: Write, audition, measure and build audio effects with the installed Wave CLI.
---

Work in the current project. Keep the source, its optional view and tests together. Work in Wave and the public view API. Generated C++ headers and bundled players are build artifacts. Use inspect, snapshot and audio probes to answer implementation questions.

1. Run `wave new Name.wave` for a bare effect. Edit using `wave guide syntax` and `wave guide dsp` or `wave guide spectral`. See [language.md](language.md) for units, host tempo and 2× or 4× oversampling.
2. Run `wave check Name.wave`. Success is silent. Fix the first diagnostic. Inspect one definition with `wave inspect Name.wave SYMBOL`. For every parameter, use `wave inspect Name.wave --json --full --fields params`. Bare `--full` includes the entire symbol graph.
3. Use `wave test Name.wave`, then `wave audition Name.wave`. It renders a level-matched A/B clip, plots and a report. Look at the relevant image, listen when possible and check faults and gain changes. For tone gain, phase and THD run `wave probe Name.wave --hz 440,3200,16000 --db -18 --rate 44100,48000,96000`. Compare settings with `wave sweep Name.wave --vary mix=0,0.5,1`. Batch check named presets with `wave sweep Name.wave --presets bank.json --input a.wav --input b.wav`. For diffuse echoes use `wave decay impulse.wav --period-ms 410` with the expected spacing. See [audio.md](audio.md).
4. For a custom editor use [views.md](views.md). Wave.onSpectrum and Wave.onAudio supply live pre/post audio. The default view is unstyled. Check reactive graphics with `wave snapshot Name.wave --time 2.75 --scale 1 --out out/view.png`. Use `--no-image --script check.js --fields script,errors` for logic checks.
5. `wave build Name.wave` packages local Mac products. `wave validate Name.wave --editor` tests both plugins, UI automation, spectra, bypass and recall. No system registration needed. `wave web Name.wave --out Name.html` makes an offline player. `wave validate Name.wave --web Name.html --play` tests muted playback, controls, live spectra and WAV loading. Leave installation to the owner.

Use `wave describe COMMAND` for flags and output. `--fields` narrows output. Use `--save result.json` for raw data and `--json` for scripts.
