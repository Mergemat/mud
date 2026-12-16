# Wave

For a new sound, write an original `.wave` effect in `examples/`. Compose DSP primitives. The default editor binds every parameter.

1. Run `./wave skill` for the command index, then `./wave skill syntax` or `./wave skill dsp` as needed. For a custom editor, see `./wave skill ui` and `docs/UI-TESTS.md`.
2. Run `./wave check FILE`, `./wave test FILE` and `./wave render FILE --signal demo --seconds 10 --out out/wet.wav`. Listen if possible. Check the audio for faults, clipping and the requested sound. Use `--fields metrics.peak,metrics.lufs` for precise values or `--save out/result.json` for large arrays.
3. Run `./wave build FILE` to produce local AU, VST3 and standalone bundles in `dist/`. Leave system plugin folders alone. For a playable web preview use `./wave web FILE`.

For toolchain changes, read `docs/SPEC.md` and run `cargo test --locked`.
