---
name: wave
description: Write, audition, measure and build audio effects with the installed Wave CLI.
---

Use the project’s entry filename in place of `Name.wave`. `wave guide TERM` reads one section of the installed manuals. `wave describe COMMAND` gives usage. Add a field fragment to find exact `--fields` paths, e.g. `wave describe compare gain`. Use `wave guide topics` if the term is unclear.

1. Edit the existing processor. In an empty folder `wave init` creates a bare gain effect. Use `wave new Name.wave` for another processor. Keep the generated plugin code. Start with `wave guide syntax` and look up primitives as needed, e.g. `delay`, `oversampling` or `spectral`. `wave check Name.wave` is silent on success.
2. `wave test Name.wave` checks the processor. Investigate faults, stress peaks and failed checks. `wave guide tests` covers custom cases, `wave guide assertions` checks time windows, `wave guide band-test` checks gain by frequency on a WAV or synthetic signal. `wave guide outside_db` checks unwanted energy. `wave guide replay` covers the editor and `wave guide "stress replay"` covers audio.
3. `wave audition Name.wave` writes matched A/B audio and plots. Listen to `clip.wav`. Use `probe` for tones, `compare --bands` for frequency ranges or `decay` for echoes.
4. For optional presets, A/B, undo or local JavaScript see `wave guide libraries`. For private DSP state see `wave guide functions`. For MIDI and sidechain see `wave guide inputs`. `wave new View.html` creates editable controls without styling. Add `view "View.html";` and see `wave guide api`. `wave ui Name.wave --out Wave.d.ts` gives typed controls. `wave guide gestures` binds a dial, `wave guide controls` covers keys and ARIA, `wave guide interactions` tests it. Check labels and resizing with `wave snapshot Name.wave --time 2 --canvas --sizes 640x400,900x560`. Add `--out new-dir --scale 1` for images.
5. For native products run `wave build Name.wave` then `wave validate Name.wave --editor`. For a player run `wave web Name.wave --out Name.html` then `wave validate Name.wave --web Name.html --play`. `wave new Strip.html --transport` creates plain player controls. For loops and Save WAV see `wave guide transport`, `wave guide player-state` and `wave guide export`. `wave guide timeline` tests playback. Leave installation to the owner.

Read your `.wave`, authored `View.html` and `Wave.d.ts`. Generated previews contain the runtime. Query live values with `wave snapshot --script`. Use `wave inspect Name.wave SYMBOL` for one definition, `--fields points.dbfs` for one column and `--save data.json` to keep large arrays on disk.
