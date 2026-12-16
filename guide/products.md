# Products

Build in the current project with the installed `wave` command. Substitute your entry filename for `Name.wave`.

```sh
wave doctor
wave build Name.wave
wave validate Name.wave
wave web Name.wave --out Name.html
```

The first build on a new computer may need `wave setup`, Xcode command line tools and internet. Native output goes into `dist/` as `Name.vst3`, `Name.component` and `Name.app`. Use the same `--out DIRECTORY` for build and validate. A cold build takes longer because it compiles the wrapper. The products are signed locally. Leave system installation, signing for distribution and DAW setup to the owner.

`validate` loads the VST3 and AU bundles in separate local processes. It checks controls, latency, state, bypass and a half-second of stereo audio against the native kernel. For sync effects choose a tempo with `--bpm 96` (default 120). Read `--fields vst3.max_abs,au.max_abs` for the largest sample errors. It does not register components, play audio or operate a DAW. Only validate trusted products. Rebuild when you change the source or view.

The HTML player is a self-contained audition file. Open it in a current desktop browser and press Play or load local audio. Its transport wraps your editor. The initial monitoring gain is −12 dB. Use `--input loop.wav` at build time to choose a different embedded loop. Pass `--bpm 96` for a synced preview. Without it the processor can choose its own tempo fallback. Use `wave snapshot Name.wave --time 2.2 --out out/ui.png` to check the real audio view without launching a plugin.
