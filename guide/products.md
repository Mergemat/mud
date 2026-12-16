# Wave products

## Build

Build in the current project with the installed `wave` command. Substitute your entry filename for `Name.wave`.

```sh
wave doctor
wave build Name.wave
wave validate Name.wave --editor
wave web Name.wave --out Name.html
wave validate Name.wave --web Name.html --play
```

The first build on a new computer may need `wave setup`, Xcode command line tools and internet. Native output goes into `dist/` as `Name.vst3`, `Name.component` and `Name.app`. Use the same `--out DIRECTORY` for build and validate. A cold build takes longer because it compiles the wrapper. The products are signed locally. Leave system installation, signing for distribution and DAW setup to the owner.

## Native validation

`validate` loads the VST3 and AU bundles in separate local processes. It checks controls, latency, state, bypass and a half-second of stereo audio against the native kernel. Add `--editor` to check that each editor opens, exchanges parameter gestures with its host, meters all four full-rate input/output channels, passes bypass and reopens. Without the flag the test stays audio-only. For sync effects choose a tempo with `--bpm 96` (default 120). Read `--fields vst3.max_abs,au.max_abs` for the largest sample errors. It does not register components, play audio or operate a DAW. Only validate trusted products. Rebuild when you change the source or view.

## Web validation

Use `validate --web Name.html` to check the actual embedded WebAssembly against Wave and test latency-compensated bypass. It needs Node.js. Pass the same `--bpm` as `wave web` or omit it in both commands. `--fields max_abs,rms,bypass_max_abs` selects sample errors. The DSP checks run without the editor or a browser. On macOS add `--play` to exercise actual Play, pause, control edits, analyzer delivery, bypass, importing a fresh WAV and restoring the loop in a silent offline WebKit player. Use it only for trusted HTML.

## Playback tests

For a playback assertion add `--script check.js --fields playback.script`. Use an expression or async body returning JSON. Throw to fail. Example for a custom canvas editor:

```js
const child = document.querySelector('iframe').contentWindow
const graph = child.document.querySelector('canvas')
if (!graph?.width) throw Error('Missing canvas')
return { width: graph.width, count: child.Wave.params.length }
```

The UI runs with the audio clock held at frame 45,056. Don’t wait for future audio frames inside the test. `--fields playback.script,playback.checkpoint` also returns the aligned input, output and residual RMS at that instant, before the muted monitor. Use `snapshot --time` to test another instant.

## Player

The HTML player is a self-contained audition file. Open it in a current desktop browser and press Play or load local audio. Its transport wraps your editor. Playback volume starts at −12 dB, downstream of the effect and bypass. Drag fully left to mute. It has no effect on plugin parameters, meters or rendered files. The local picker accepts audio, including WAV, AIFF, MP3, M4A, FLAC and Ogg. Actual decoding depends on the browser. At build time `--input loop.wav` embeds a mono or stereo WAV. Pass `--bpm 96` for a synced preview. Without it the processor can choose its own tempo fallback. Use `wave snapshot Name.wave --time 2.2 --out out/ui.png` to check the real audio view without launching a plugin.
