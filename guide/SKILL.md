---
name: mud
description: Write, audition, measure and build audio effects with the installed MUD CLI.
---

Use the project’s entry filename in place of `Name.mud`. `mud guide TERM` reads one section of the installed manuals. `mud describe COMMAND` gives usage. Add a field fragment to find exact `--fields` paths, e.g. `mud describe compare gain`. Use `mud guide topics` if the term is unclear.

1. Edit the existing processor. In an empty folder `mud init` creates a bare gain effect. Use `mud new Name.mud` for another processor. Keep the generated plugin code. Start with `mud guide syntax` and look up primitives as needed, e.g. `delay`, `oversampling` or `spectral`. `mud check Name.mud` is silent on success.
2. `mud test Name.mud` checks the processor. Investigate faults, stress peaks and failed checks. `mud guide tests` covers custom cases, `mud guide assertions` checks time windows, `mud guide band-test` checks gain by frequency on a WAV or synthetic signal. `mud guide outside_db` checks unwanted energy. `mud guide replay` covers the editor and `mud guide "stress replay"` covers audio.
3. `mud audition Name.mud` writes matched A/B audio and plots. Listen to `clip.wav`. Use `probe` for tones, `compare --bands` for frequency ranges or `decay` for echoes.
4. Start with `mud guide view`. Author native views in `View.tsx`. Use `mud guide TSX`, `mud guide components`, `mud guide "signals UI"`, `mud guide actions` and `mud guide shader` as needed. The processor owns sound, the engine measures and the view draws. `mud ui Name.mud --out MUD.d.ts` writes project-specific types. Test the browser preview with `mud snapshot Name.mud --time 1.25 --canvas --sizes 640x400,900x560`. For actual native images add `--capture out/native` to editor validation. For an explicit HTML project use `mud guide API` and `mud guide libraries`.
5. For animation or custom interaction use `mud guide Canvas` in the same TSX. Use WGSL for portable shaders. On Mac run `mud rehearse Name.mud --build --capture out/take` and inspect 000000.png. Use `mud guide rehearse` for event scripts, recording and visual regression. A browser fallback cannot verify GPU artwork. Use `mud guide model` for learned processing and `mud guide portable` for CMake exports.
6. For native products run `mud build Name.mud` then `mud validate Name.mud --editor`. For a player run `mud web Name.mud --out Name.html` then `mud validate Name.mud --web Name.html --play`. `mud new Strip.html --transport` creates plain player controls. For loops and Save WAV see `mud guide transport`, `mud guide player-state` and `mud guide export`. `mud guide timeline` tests playback. Leave installation to the owner.

Read your `.mud`, authored `View.tsx` and `MUD.d.ts`. Generated previews contain the runtime. Query live values with `mud snapshot --script`. Use `mud inspect Name.mud SYMBOL` for one definition, `--fields points.dbfs` for one column and `--save data.json` to keep large arrays on disk.
