---
name: wave
description: Write, audition, measure and build audio effects with the installed Wave CLI.
---

Work in the current project. Look up one question at a time with `wave guide TERM` or `wave describe COMMAND`. Generated headers and player HTML are build products. Inspect the source, measure the sound and test the public view API.

1. `wave new Name.wave` creates bare gain. Use `wave guide syntax` and `wave guide dsp` or `wave guide spectral`. Type-check with `wave check Name.wave`. Success is silent.
2. `wave inspect Name.wave SYMBOL` shows a definition. `--json --full --fields params` on the file returns all controls. Bare `--full` includes the entire symbol graph.
3. `wave test Name.wave` checks the processor. `wave audition Name.wave` writes matched A/B audio and plots. Listen and check faults, clipping and levels. Use `probe` for tones, `sweep` for presets, `compare --bands` for frequency ranges or `decay` for repeats.
4. For a custom view read `wave guide ui`. Check it with `wave snapshot Name.wave --time 2.75 --scale 1` or `--no-image --script check.js --fields script,errors`.
5. `wave build Name.wave` and `wave validate Name.wave --editor` test AU and VST3 locally. `wave web Name.wave --out Name.html` and `wave validate Name.wave --web Name.html --play` test muted playback, controls and file import. Leave installation to the owner.

Use `--fields points.dbfs` for a column, `points.0.dbfs` for one value, `--save result.json` for full data on disk and `--json` for scripts.
