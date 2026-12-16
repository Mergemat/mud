---
name: wave
description: Write, audition, measure and build audio effects with the Wave CLI.
---

Run these commands in the current project. Substitute your own plugin name.

1. `wave new Name.wave` creates a minimal effect. Edit it using `wave skill syntax` and `wave skill dsp`. See [language.md](language.md) for unit rules.
2. `wave check Name.wave` succeeds silently. Fix the first reported location. Read one definition with `wave inspect Name.wave SYMBOL`.
3. `wave test Name.wave` checks state, automation and block sizes. Audition with `wave render Name.wave --signal demo --seconds 10 --out out/wet.wav`. Check level, clipping and faults. See [audio.md](audio.md) for targeted measurements.
4. For a custom editor, see [views.md](views.md). With no view, parameters use plain HTML inputs.
5. `wave build Name.wave` writes local Mac bundles in `dist/`. `wave web Name.wave --out Name.html` creates a playable file. Leave installation to the owner.

Use `--fields metrics.lufs,metrics.peak` to narrow a result, `--save out/result.json` for large arrays, or `--json` for scripting.
