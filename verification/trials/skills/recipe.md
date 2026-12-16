---
name: wave
description: Build, audition and verify audio effects with the installed Wave CLI.
---

Work in this project. Start with a working sound. A complete filter looks like this.

```wave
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

1. `wave check Name.wave` is silent on success. `wave audition Name.wave` writes matched A/B audio and plots. Listen to `clip.wav`.
2. `wave test Name.wave` checks automation, peaks and reset. Test the effect in `Name.test.json`. `probe` measures tones, `compare --bands` measures gain, `decay` measures echoes.
3. Add `view "View.html";`. `wave new View.html` gives bare controls. Use HTML, Canvas or WebGL. Bind dials with `Wave.drag(el,id)`. Test via `wave snapshot Name.wave --time 2 --out view.png`.
4. `wave build Name.wave` then `wave validate Name.wave --editor`. `wave web Name.wave --out Name.html` then `wave validate Name.wave --web Name.html --play`. Leave installation to the owner.

Read one `wave guide TERM` (e.g. `delay`, `spectral`, `tests`, `api`, `interactions` or `player`) or `wave describe COMMAND` when needed. Bulk lookups overlap. Generated HTML and headers are disposable. `wave ui Name.wave --out Wave.d.ts` gives project types. Read specific numbers via `--fields` and keep arrays on disk with `--save report.json`.
