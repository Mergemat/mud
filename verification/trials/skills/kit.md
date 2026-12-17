---
name: mud
description: Write, audition, measure and build audio effects with the installed MUD CLI.
---

Work in the current project. `mud guide TERM` reads one section of the installed manuals. `mud describe COMMAND` gives its arguments and results. Use `mud guide topics` if the term is unclear.

1. `mud new Name.mud` creates bare gain. Start with `mud guide syntax` and look up primitives as needed, e.g. `delay`, `oversampling` or `spectral`. `mud check Name.mud` is silent on success.
2. `mud test Name.mud` checks the processor. Investigate faults, stress peaks and failed checks. `mud guide tests` covers custom cases, `mud guide assertions` checks time windows, `mud guide band-test` checks gain by frequency on a WAV or synthetic signal. `mud guide outside_db` checks unwanted energy. `mud guide replay` covers the editor and `mud guide "stress replay"` covers audio.
3. `mud audition Name.mud` writes matched A/B audio and plots. Listen to `clip.wav`. Use `probe` for tones, `compare --bands` for frequency ranges or `decay` for echoes.
4. `mud new View.html` creates editable controls without styling. Add `view "View.html";` and see `mud guide api`. `mud ui Name.mud --out MUD.d.ts` gives typed controls. `mud guide gestures` binds a dial and `mud guide interactions` tests it. Check labels and resizing with `mud snapshot Name.mud --time 2 --canvas --sizes 640x400,900x560`. Add `--out new-dir --scale 1` for images.
5. For native products run `mud build Name.mud` then `mud validate Name.mud --editor`. For a player run `mud web Name.mud --out Name.html` then `mud validate Name.mud --web Name.html --play`. For loops, controls and Save WAV see `mud guide player` and `mud guide export`. `mud guide timeline` tests playback. Leave installation to the owner.

Inspect `.mud` and view sources. Generated headers and players are disposable. Use `mud inspect Name.mud SYMBOL` for one definition, `--fields points.dbfs` for one column and `--save data.json` to keep large arrays on disk.
