---
name: mud
description: Build, audition and verify audio effects with the installed MUD CLI.
---

Work in this project. Start with a working sound. A complete filter looks like this.

```mud
plugin Glow "GloW" {
    param tone "Tone": Hz = 1800Hz in 30Hz..20000Hz smooth 15ms;
    state y = 0;
    process {
        let a = exp(-tau * (tone / samplerate));
        y = input + a * (y - input);
        output = y;
    }
}
```

Per sample, `input` is this channel, `other` its opposite. Each channel has separate state and buffers. Types are `Float Hz ms dB Bool`. Use `gain(drive)` for dB, `oversample 4;` for nonlinear work and `observe tap = x;` for probes.

1. `mud check Name.mud` is silent on success. `mud audition Name.mud` writes matched A/B audio and plots. Listen to `clip.wav`.
2. `mud test Name.mud` checks automation, peaks and reset. Test the effect in `Name.test.json`. `probe` measures tones, `compare --bands` measures gain, `decay` measures echoes.
3. Add `view "View.html";`. `mud new View.html` gives bare controls. Use HTML, Canvas or WebGL. Bind dials with `MUD.drag(el,id)`. Test via `mud snapshot Name.mud --time 2 --out view.png`.
4. `mud build Name.mud` then `mud validate Name.mud --editor`. `mud web Name.mud --out Name.html` then `mud validate Name.mud --web Name.html --play`. Leave installation to the owner.

Read one `mud guide TERM` (e.g. `delay`, `spectral`, `tests`, `api`, `interactions` or `player`) or `mud describe COMMAND` when needed. Bulk lookups overlap. Generated HTML and headers are disposable. `mud ui Name.mud --out MUD.d.ts` gives project types. Read specific numbers via `--fields` and keep arrays on disk with `--save report.json`.
