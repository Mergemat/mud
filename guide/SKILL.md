---
name: wave
description: Write, audition, measure and build audio effects with the installed Wave CLI.
---

Work in the current project. `wave guide TERM` reads one section of the installed manuals. `wave describe COMMAND` gives its arguments and results. Use `wave guide topics` if the term is unclear.

1. `wave new Name.wave` creates bare gain. Start with `wave guide syntax` and look up primitives as needed, e.g. `delay`, `oversampling` or `spectral`. `wave check Name.wave` is silent on success.
2. `wave test Name.wave` checks the processor. Investigate faults, stress peaks and failed checks. `wave guide tests` covers custom cases, `wave guide assertions` checks time windows, `wave guide band-test` checks gain by frequency on a WAV or synthetic signal. `wave guide outside_db` checks unwanted energy. `wave guide replay` covers the editor and `wave guide "stress replay"` covers audio.
3. `wave audition Name.wave` writes matched A/B audio and plots. Listen to `clip.wav`. Use `probe` for tones, `compare --bands` for frequency ranges or `decay` for echoes.
4. `wave new View.html` creates editable controls without styling. Add `view "View.html";` and see `wave guide api`. `wave ui Name.wave --out Wave.d.ts` gives typed controls. `wave guide gestures` binds a dial and `wave guide interactions` tests it. Test gestures with `wave snapshot Name.wave --no-image --script check.js --fields script,errors`. Use `--time 2 --scale 1` for a reactive capture.
5. For native products run `wave build Name.wave` then `wave validate Name.wave --editor`. For a player run `wave web Name.wave --out Name.html` then `wave validate Name.wave --web Name.html --play`. For multiple loops, Save WAV or custom playback controls use `wave guide player`. Leave installation to the owner.

Inspect `.wave` and view sources. Generated headers and players are disposable. Use `wave inspect Name.wave SYMBOL` for one definition, `--fields points.dbfs` for one column and `--save data.json` to keep large arrays on disk.
