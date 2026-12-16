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

Use `validate --web Name.html` to check the actual embedded WebAssembly against Wave and test latency-compensated bypass. It needs Node.js. Pass the same `--bpm` as `wave web` or omit it in both commands. `--fields max_abs,rms,bypass_max_abs` selects sample errors. The DSP checks run without the editor or a browser. On macOS add `--play` to exercise actual Play, pause, control edits, analyzer delivery, bypass, importing a fresh WAV and restoring the loop in a silent offline WebKit player. Save WAV is checked against a native render on a short fixture. Read `--fields playback.export` for the sample error and bypass check. Use it only for trusted HTML.

## Playback tests

For a playback assertion add `--script check.js --fields playback.script`. Use an expression or async body returning JSON. Throw to fail. Example for a custom canvas editor:

```js
const child = document.querySelector('iframe').contentWindow
const graph = child.document.querySelector('canvas')
if (!graph?.width) throw Error('Missing canvas')
return { width: graph.width, count: child.Wave.params.length }
```

The UI runs with the audio clock held at frame 45,056. Don’t wait for future audio frames inside the test. `--fields playback.script,playback.checkpoint` also returns the aligned input, output and residual RMS at that instant, before the muted monitor. For moving meters see `wave guide timeline`.

## Timeline

`wave validate Name.wave --web Name.html --timeline test.js --fields playback.script` runs a trusted test in muted WebKit on macOS. In `test.js` change a control or bypass, then advance measured audio.

```js
const wet = await WaveTest.advance(2)
WavePlayer.setBypass(true)
const dry = await WaveTest.advance(3)
if (dry.rms_dbfs.difference !== null) throw Error('Bypass changed audio')
return [wet.rms_dbfs, dry.rms_dbfs]
```

Each step advances 4,096 samples at 48 kHz. Default one step, 32 total. Keep playback running. Await calls in order. Results include `context_frame`, `end_frame` of the latest editor measurement, `valid_frames`, `bypass` and `rms_dbfs` (input, output, difference, null at silence). Allow time for fades and plugin latency. Read your UI in `document.querySelector('#editor').contentDocument`.

## Player

`wave web Name.wave --out Name.html` bundles a standalone player with DSP, your editor and a demo. Use `--input Bass.wav --input Keys.wav` to add a selector. Each source is a mono or stereo WAV, up to 24 million frames combined. `--bpm 96` sets the simulated tempo. The picker opens a local WAV or browser-supported recording.

Press Play to listen. Switching recordings stops playback. Bypass keeps the effect running. Volume controls monitoring from mute to 0 dB, initially −12 dB. `Save WAV` exports the current settings. Use `--transport Controls.html` for an entirely custom player strip. See `wave guide transport`. Test the built file with `wave validate Name.wave --web Name.html --play`, adding the same `--bpm` if used.

## Transport

`wave web Name.wave --transport Controls.html --out Name.html` replaces the playback strip with your own trusted, self-contained HTML. It leaves your plug-in view alone. Minimal `Controls.html` follows.

```html
<button disabled>Play</button>
<button>Save WAV</button>
<script>
const p = parent.WavePlayer
const [play, save] = document.querySelectorAll("button")
play.onclick = p.toggle
save.onclick = p.download
p.subscribe(s => {
  play.textContent = s.playing ? "Pause" : "Play"
  play.disabled = !s.ready || s.busy
  save.disabled = play.disabled || s.rendering
})
p.resize(48)
</script>
```

`p.loops` has the labels. `p.select(i)` picks a zero-based index. `p.open()` opens a picker. `p.openFile(file)` loads a File. Drop works by default. `p.setBypass(true)` and `p.setGain(-12)` change monitoring. Read `p.state` for time, rate, duration and status. See `wave guide export` for audio export.

## Save WAV

The stock web player includes Save WAV. It snapshots controls and renders one pass from reset with the declared latency removed. It keeps the decoded frame count and rate without adding a tail. Bypass exports the original samples. The volume slider, listening clamp and current play position have no effect.

For echoes, use `await parent.WavePlayer.render({tail: 12, trimTail: -90})` or pass the same options to `download`. The player adds 12 seconds of silence without changing the source. It searches that entire extension for the last sample above −90 dBFS in either channel, preserving 250 ms after it within the limit. No echo keeps the original length. Omit `trimTail` for a fixed duration. The frame cap includes the tail.

The result is stereo float32, including peaks over 0 dBFS. PCM and float WAVs at 8–192 kHz keep their source rate. Browser-decoded formats use 48 kHz. Use mono or stereo recordings up to 24 million frames.

From a custom transport call `parent.WavePlayer.download()` on click or `await parent.WavePlayer.render()` to receive the WAV Blob. Offline CLI equivalent for WAV input is `wave render Name.wave --input loop.wav --align --out wet.wav` with the same `--set` and `--bpm`.
