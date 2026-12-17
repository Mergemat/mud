# Play a Wave effect offline

From the repository root, build the example and open the resulting HTML file directly in Safari or Chrome.

```sh
./wave web examples/Parallax.wave --out out/Parallax.html
```

Copy just that file to another computer. It contains the editor, a ten-second stereo demo, the compiled DSP and the player. Playback needs no server, browser extension, network connection or installed Wave tools.

Pass `--input loop.wav` once to replace the demo. Repeat it for a menu of recordings. Each label is the filename without its extension. Wave accepts up to 24 million frames total across the embedded WAVs. Each keeps its frame count and rate, 8–192 kHz. One second of stereo float32 adds about 500 KiB at 48 kHz or 1,000 KiB at 96 kHz after base64 encoding. A large HTML file needs additional memory when opened.

## Listening

- **Play** starts audio on a user gesture. **Pause** freezes the loop and effect state. Press Play to resume. The moving line shows the loop position.
- **Bypass** crossfades to the original signal over 8 ms. The effect keeps running so its delay lines and modulation stay current. The player continuously delays the dry signal by the kernel's reported latency, even with bypass off. This keeps both sides aligned through the transition. Lumen adds 2,048 samples and Ember adds 72.
- **Load audio** opens a local file. Dropping one on the page works too, unless your own view handles the drop first. The player reads mono and stereo PCM (8, 16, 24 or 32 bit) and float (32 or 64 bit) WAVs directly. Browser codecs for formats such as AIFF, MP3, M4A, FLAC and Ogg vary by engine and decode at 48 kHz. Loading pauses playback. Unsupported files leave the previous clip available. The return button restores the first embedded recording. Neither action writes to the page on disk.
- **Save WAV** renders one pass of the selected recording through the processor with the current settings. See [Exporting audio](#exporting-audio) below.
- **Output gain** starts at −12 dB and goes up to 0 dB. The left endpoint mutes. This monitor level comes after the plugin, its meters and bypass. It does not alter the effect's controls or audio files. Gain changes fade over 12 ms. Use Tab to reach the controls, Space or Return on buttons and arrow keys on the gain slider.

The upper amber trace shows the left source channel. The lower cyan trace shows the right. Both use one linear scale fitted to the louder channel, with separate zero lines and red ticks above ±1. Hover or focus the waveform to read the source interval in milliseconds, sample peak and RMS in dBFS. Arrows step through intervals. Shift moves ten at a time, Page Up and Page Down move 100, Home and End jump to the edges and Escape dismisses the readout.

The player measures each decoded source sample once, before processing or resampling. It divides each channel into up to 1,600 non-overlapping windows and shows the signed extrema. Mono loads use the same data on both lanes. Values are independent of bypass and listening gain. Use `wave analyze` on a saved render for output true peak and integrated loudness.

The player silences non-finite samples and clamps each channel to ±1 before the listening gain, including in bypass. The stereo peak report and scope use the same signal as the full-rate analyzer, before this listening clamp. A 1.5 peak remains measurable at +3.52 dBFS. Keep the device volume low for the first listen. For a complete unclipped float recording, use `./wave render`.

## Exporting audio

Save WAV starts from reset and removes the processor's declared latency. The file is stereo float32 at the selected recording's rate, up to 24 million frames. The render preserves the frame count. Include silence at the end to keep echoes. Bypass exports the decoded source. The player's output gain, ±1 listening clamp, current play position and accumulated delay memory do not affect the file. Monitor exported audio at a low level first because float audio can exceed 0 dBFS.

A fresh WebAssembly instance uses the same DSP as playback. Offline processing runs in a worker where the browser allows it. The fallback periodically yields the main thread. For a reproducible equivalent using the CLI, match the controls and tempo and align the output.

```sh
./wave generate demo --seconds 5 --out out/Keys.wav
./wave render examples/Parallax.wave --input out/Keys.wav --align --out out/Keys-wet.wav
```

## Custom playback controls

To give a single-file demo its own transport, supply a second, self-contained HTML document up to 8 MiB. [Transport.html](../examples/Transport.html) is a working example. The same editor continues to work in a DAW and has no transport dependency.

```sh
./wave new out/Strip.html --transport
./wave generate pink --seconds 2 --out out/Noise.wav
./wave web examples/Parallax.wave --input out/Keys.wav --input out/Noise.wav \
  --transport out/Strip.html --out out/Player.html
./wave validate examples/Parallax.wave --web out/Player.html --play
./wave ui examples/Parallax.wave --out out/Wave.d.ts
```

Use the public `parent.WavePlayer` from the transport document. Its frame replaces the stock controls. It starts at 96 CSS pixels high. The initial callback to `subscribe` runs immediately. Disable play until `state.ready` and during `state.busy`. Check `state.rendering` before exporting. Read `state.status` to show load errors. No build step or library is needed to subscribe. For a small starting point run `wave guide transport`.

| Task | Interface |
| --- | --- |
| Observe | `state` and `subscribe(fn)` with an unsubscribe result. Time and duration are seconds. The rate is Hz. |
| Choose | `loops` and `select(i)` for embedded recordings from zero. Local files have index −1. `open()` shows the picker and `openFile(file)` loads a supplied File. |
| Listen | `toggle()`, `setBypass(boolean)`, `setGain(db)` in −60 to 0, with −60 muted. Start playback or the picker from a user gesture. |
| Export | `download()` for a file or `await render()` for a Blob. |
| Fit | `resize(height)` in CSS pixels. |
| Verify | `wave snapshot out/Player.html --out out/player.png --fields player.transport.controls.label,player.transport.accessibility.unlabeled` lists the custom controls and any missing labels. `wave validate … --web … --play` tests the player and samples. |

For echo and reverb exports from a custom transport, set an explicit
upper bound. This leaves the selected loop, playhead and monitor level alone.

```js
const file = await parent.WavePlayer.render({tail: 12, trimTail: -90})
// Or on a button click, use the same settings with WavePlayer.download.
```

`tail` adds silence **before processing** in seconds. The source plus
extension must fit in 24 million frames. `trimTail` searches the entire
extension for the last sample above the dBFS level on either side,
retaining another 250 ms when space allows. It preserves the source
duration even for silent input. It cannot find echoes beyond the cap.
Omitting `trimTail` keeps the fixed extension, and omitting both options
keeps the original length. This also applies in bypass. For a CLI check
use `wave render Delay.wave --input loop.wav --align --tail 12 --trim-tail -90 --fields tail`.
The CLI reports whether the cap cut into the extra 250 ms.

The [public TypeScript declarations](../ui/wave.d.ts) cover the web player and editor. Generating them from `wave ui` specializes control names. Changing your `.wave` parameter list requires regenerating the declarations. Keep changes to your own source files. Rebuilding replaces the generated player.

## Validate an exported player

Use a trusted local HTML product and its Wave source. The validator needs Node with WebAssembly support and no npm packages.

```sh
./wave web examples/Pulse.wave --bpm 96 --out out/Pulse.html
./wave validate examples/Pulse.wave --web out/Pulse.html --bpm 96 --json
```

Pass the same tempo to both commands or omit it from both. At 96 BPM, `Wave.tempo.beatMs` is 625. An unset tempo gives `hasTempo: false`, a fallback of 120 BPM and 500 ms per quarter note. The validator reports this as `bpm: 0`, `effective_bpm: 120` and `has_tempo: false`. An explicitly supplied 120 BPM sets `has_tempo: true`.

Validation checks product identity, kernel and editor fingerprints, the ordered control schema, the embedded WebAssembly digest, tempo and reported latency. New exports also include digests of the serialized loop rates and samples and any custom transport. These detect accidental changes to bundled data. It compares 24,000 stereo frames of a fresh 48 kHz probe against the native kernel at default controls in 128-frame blocks. This test is independent of the chosen listening loop. The raw render includes startup latency. It must have no non-finite outputs or recovered faults, `max_abs` under 0.0001 and `rms` under 0.000005, measured before listening protection.

For `bypass` the validator requires the embedded audio engine to match the local SDK exactly. It runs that SDK engine in settled bypass and checks every stereo sample against the input delayed by `latency_samples` with initial silence and the same ±1 clamp. The expected `bypass_max_abs` is zero. This check runs the embedded WebAssembly. It never evaluates JavaScript taken from the HTML. It does not exercise the editor, the browser's audio graph or the 8 ms crossfade. The browser and transition tests below cover those paths.

Rebuild with `wave web` after source, editor or engine changes, or if the player predates product receipts. Receipts detect stale builds and damaged payloads. They do not authenticate the publisher. Validate only trusted files.

### Exercise the player in WebKit

On macOS, add `--play` to run an offline browser check after the kernel comparison succeeds. This option executes the exported player's JavaScript and custom editor. Use it only for files you trust.

```sh
./wave validate examples/Pulse.wave --web out/Pulse.html --bpm 96 --play
./wave validate examples/Pulse.wave --web out/Pulse.html --bpm 96 --play --json --fields playback
```

A hidden WKWebView suspends media playback before loading the page. The harness routes the actual player graph through an `OfflineAudioContext` and mutes the player's own monitor. It renders 49,152 frames at 48 kHz into RAM and requires both monitor channels to remain exactly zero. It never opens a live audio context or touches the system volume.

The playback test imports a generated 250 ms mono WAV at 44.1 kHz via the
real file input. It checks the decoded duration and restores the built-in loop.
No personal files are used. The import happens after playback verification.

The CLI then captures the real **Save WAV** action in memory. It loads
11,025 stereo frames at 44.1 kHz, returns all controls to their defaults
and compares every header byte and every sample with a separate
latency-aligned native render at the same tempo. The native pass uses
127-frame blocks. Asymmetric end markers exercise channel order and the last
partial block. Maximum error must stay below 0.0001 and RMS error below
0.000005. Bypass must reproduce every byte, including signed zero.
This probe exercises a small known input regardless of the size of the
player's recording. It does not touch the Downloads folder.

```sh
wave validate examples/Pulse.wave --web out/Pulse.html --bpm 96 --play --fields playback.export
```

To test a custom control or canvas, add `--script check.js`. The test runs in the
player at frame 45,056 with the transport playing and the offline audio clock
held still. The editor and UI message loop remain active. A script can be an
expression or an async body returning JSON. Throw to fail. Avoid awaiting
future audio frames at this checkpoint. For a scrolling history with many
updates, use `wave snapshot --history 3`.

Read `--fields playback.script,playback.checkpoint` to interpret a meter.
The checkpoint uses the most recent aligned stereo window delivered to the
editor just before the test. `context_frame` is the graph position.
`end_frame` counts valid pairs since resume. `valid_frames` excludes any
startup padding. `rms_dbfs` gives input, output and output minus input,
with JSON `null` for silence. The difference measures the residual signal,
so a phase change alone can make it nonzero. This window can include the
bypass fade. The intentionally muted `monitor_peak` says nothing about the
processor's output. Check other times with `wave snapshot --time`.

```js
const editor = document.querySelector('iframe').contentWindow
const canvas = editor.document.querySelector('canvas')
if (!canvas || !canvas.width) throw Error('No active canvas')
return { width: canvas.width, params: editor.Wave.params.length }
```

```sh
./wave validate examples/Lumen.wave --web dist/Lumen.html --play --script check.js --fields playback.script
```


The harness activates the Play button, changes the first editable control, engages bypass, pauses, resumes, disengages bypass and restores the original value. `playback.parameter_updated` checks the edit in the subscription, subsequent audio frames and the message sent to the processor. It is `null` on a plugin without controls. `playback.engine` reports `worklet` or `compatibility`. The test requires continuing full-rate `Wave.onAudio` and `Wave.onSpectrum` callbacks, overlapping four-channel sample histories and exact agreement between the aligned input and output during settled bypass. `playback.overlaps` counts successive matching windows across each uninterrupted run.

On the test Mac, Pulse delivered 24 stereo windows, 24 spectra and 22 matching overlaps, with four complete windows in bypass. Callback counts can vary. Use the numeric comparison above for independent latency verification. The offline check measures transport behavior and data flow. It cannot predict real-time glitches, output-device latency or browser policies for physical user gestures.

### Test a moving meter

Run a trusted JavaScript file in a muted offline WebKit player on macOS.
The `--timeline` option implies `--play`. Choose one of `--script` and
`--timeline`. Both start at the same checkpoint. Only the latter provides
`WaveTest`, a local argument that the production page never receives.

```sh
wave web examples/Trace.wave --out dist/Trace.html
wave validate examples/Trace.wave --web dist/Trace.html --timeline test.js --fields playback.script
```

Save this as `test.js` to check the actual editor's numeric cursor across
successive windows while the same processor instance keeps running.

```js
const child = document.querySelector('#editor').contentDocument
const read = () => child.getElementById('reading').dataset
const before = await WaveTest.advance()
const next = await WaveTest.advance(3)
if (next.end_frame <= before.end_frame || +read().end !== next.end_frame)
  throw Error('Stale meter')
return { frame: next.context_frame, hz: +read().hz, rms: next.rms_dbfs.output }
```

Each step advances the offline graph by 4,096 samples at 48 kHz. Call
`await WaveTest.advance(n)` for a positive integer number of steps, one
by default, up to 32 in total. Calls must run in sequence. Change controls
through the editor or `Wave.begin`, `Wave.set` and `Wave.end`. Bypass via
`WavePlayer.setBypass(true)`. Keep the transport playing, the same source
selected and monitor gain muted. Allow at least three windows for the
bypass fade and a settled history. Long-latency processors may need more.

The clock moves only on request while the script runs. Each call waits
for a fresh measurement and the editor's animation queue. The returned
`context_frame` is the exact offline frame. The measurement's `end_frame`
uses the current editor segment, which can lag the clock through latency,
pause or batched updates. `valid_frames` counts available sample pairs.
`bypass` is the requested state. Compare `rms_dbfs.difference` against
the actual signal to verify the result. Zero energy reads as `null`.

`playback.timeline` reports requested windows and final test position.
`playback.frames` includes the reserved tail of the offline render,
180,224 frames with a timeline and 49,152 otherwise. No audio buffers,
frame-by-frame event logs or images are returned unless the author adds
them to the script result.

## Live editor analysis

A custom editor can compare input and output at the full audio context rate. For example, draw a display of the gain change at 1 kHz.

```js
const unsubscribe = Wave.onSpectrum(({ stopped, binHz, input, delta }) => {
  const bin = Math.round(1000 / binHz);
  const label = document.getElementById('gain-at-1k');
  label.textContent = stopped || input[bin] < -90 ? '—' : delta[bin].toFixed(1) + ' dB';
});
// Call unsubscribe() when the display closes.
```

Each snapshot contains `rate`, `fftSize` (4096), `binHz` and three 2,049-element Float32Arrays covering DC through Nyquist. The Hann-windowed `input` and `output` magnitudes use mean stereo power in dBFS with a −144 dBFS floor. Opposite-polarity channels retain their energy. `delta` is output minus input in dB. Ignore bins with negligible input when interpreting the change.

For raw samples, `Wave.onAudio(fn)` delivers the same time span as `{ rate, input: [left, right], output: [left, right], discontinuity, stopped }`. Each channel is a 4,096-sample Float32Array, oldest first. Both APIs compare the latency-aligned dry signal against the selected wet or bypass signal **before** the listening clamp and output gain. Spectrum levels can therefore exceed 0 dBFS. The snapshots can overlap or skip samples and are intended for display. For accurate scrolling use `endFrame`, `validFrames`, `advanceFrames` and `gapFrames` as in [Views](../guide/views.md).

The first subscriber to either API enables one shared 64 KiB stereo history. The last unsubscribe stops capture and transmission. The first snapshot after starting or resuming is flagged `discontinuity` and pads unavailable history with silence. Pausing sends a final silent snapshot marked `stopped` if the display had received data. The editor computes FFTs only when a spectrum listener is present.

The bridge counts only real input/output pairs after latency compensation.
For a kernel with 8,448 frames of latency, 9,600 processed frames yield
1,152 valid frames on an uninterrupted initial capture. `endFrame` counts
aligned pairs in the current stream. `advanceFrames` and `gapFrames` help
distinguish overlapping snapshots from lost intervals. On pause the player
clears the display, rejects stale queued peaks after resume and continues
the existing effect and bypass state. Rebuild older HTML exports to update
their embedded player.

## Build from an emitted plugin

```sh
./wave emit examples/Parallax.wave --out out/generated
./wave generate demo --seconds 10 --amp 0.45 --out out/loop.wav
web/build.sh "$PWD/out/generated" "$PWD/out/loop.wav" "$PWD/out/Parallax.html"
```

The entry point is `web/build.sh GEN_DIR SOURCE_WAV OUTPUT_HTML`. Use absolute paths. The input directory must contain matching `kernel.hpp`, `metadata.json` and self-contained `editor.html` from the same emit. The low-level builder accepts stereo IEEE float32 WAVs at 8–192 kHz, including extensible float WAV. It writes the HTML atomically and returns nonzero on failure.

The builder uses Python 3, curl and tar. On first use it downloads [WASI SDK 27.0](https://github.com/WebAssembly/wasi-sdk/releases/tag/wasi-sdk-27), verifies the host archive against a pinned SHA-256 digest and extracts it under `.tools/web/`. Nothing is installed globally. To prepare the SDK while online, run `python3 -B web/sdk.py`. Subsequent builds reuse the local compiler. Node and Playwright are only used for verification.

## Runtime

The embedded loop uses its recorded rate for the Web Audio `AudioBuffer`. The browser converts playback to the live audio context rate, which the player requests at 48 kHz and otherwise leaves at the browser default. The kernel's input and output and the live FFT use the actual context rate. Oversampling runs inside the processor. If the browser rejects a source rate, the player keeps the samples in a 48 or 44.1 kHz buffer and scales `playbackRate` by the source-to-buffer rate ratio. The pitch and loop duration stay the same. For offline measurements at the exact source rate, use `./wave render`.

The C++ wrapper compiles the emitted header as a WebAssembly reactor. There are no JavaScript DSP replacements or required WASI imports. The player compiles the module once on the main thread. An AudioWorklet instantiates it and calls `prepare` at the actual audio context rate before taking views of the module's memory. It stages planar stereo in fixed-size buffers and splits larger render quanta as necessary. An inline `data:` module works with local file origins. If the browser blocks worklets, a compatibility path runs the same module through a 1,024-frame ScriptProcessor where available. That path has more latency and can glitch under UI load.

An iframe with `srcdoc` preserves the editor's own document, CSS and viewport. The player and editor share the same [public `window.Wave` interface](../guide/views.md). Use `Wave.subscribe(fn)` for control values, tempo, stereo peaks and a 256-sample mono trace. The player sends changes in declaration order. Metering runs near 30 Hz with at most one frame awaiting acknowledgement. When a view subscribes to waveform or spectrum history above 96 kHz, the target increases to 60 Hz. A delayed meter uses the current editor values, so it cannot rewind edits. The current player and snapshot runner can also drive earlier static editors. The preview's content policy allows embedded scripts and data assets and blocks external resource loads. Use trusted, self-contained editors.

## Verification

With the release CLI built, run the verification commands from the repository root.

```sh
python3 -B web/test.py
python3 -B web/test.py --browser
python3 -B web/test_validate.py
python3 -B ui/runner/test.py
node web/tests/source.cjs
WAVE="$PWD/target/release/wave" node web/tests/export.cjs --browser
node verification/types/check.mjs
```

The first command uses Node to run the WebAssembly bytes extracted from each HTML file. It compares 480,000 stereo frames per plugin against the native C++ renderer at 48 kHz with 128-frame blocks. Parallax and Trim exercise sample-offset edits, Pulse syncs to 96 BPM, Ember runs at 4× internally and Lumen processes stereo spectra. NumericState exercises stereo state without parameters. MathProbe uses the math library and two 60-second delay buffers. Glass uses a unity spectral mask to test the 2,048-sample delay, including both bypass transitions. Spread checks the 8,192-point transform with an extra 256 samples of scheduling latency through 192 kHz. The tests also cover reset, memory stability, output protection, meter back pressure, history wraparound and subscriber changes, a 16 kHz context rate, reproducible builds and preservation of the previous page on invalid input.

The second command adds headless Chromium and WebKit using Playwright Core 1.64.0 and its pinned browser builds under `.tools/web/`. Initial tool downloads need a connection. With the toolchain cached, set `PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1` to skip the browser installer. The tests open `file:` URLs with networking disabled, measure audio through a silent test sink, exercise current and legacy editor interfaces, cancel a pointer gesture, load a short 44.1 kHz mono WAV, and check tempo, transport state, gain, bypass, fallback audio and small-screen layout. A 16 kHz stereo tone with unequal, opposite-polarity channels verifies full-rate FFT bins, unclipped raw samples, gain and bypass, live subscriptions and pause/resume. The tests do not change system volume.

The source tests compare exact samples and rates for 90 combinations, including extensible WAVs with unused low bits. The export tests compare processor output against native rendering at the source rate. They cover worker and fallback rendering, variable latency, bypass, float headroom and recording boundaries. The type tests check control IDs and value types in strict TypeScript.

The validator tests accept matching exports and reject stale products, incorrect tempos, altered payloads, oversized pages, a missing dry delay and sample errors, including the last right-channel sample. On macOS they also exercise the offline WebKit player, the compatibility path, missing control and bypass messages and reversed bypass polarity. The final command exercises the macOS WebKit snapshot runner, including interrupted gestures and replay of audio, spectra and tempo in current and older editors.

The rate tests embed 200 ms loops at 8,000, 12,345, 44,100, 48,000, 96,000 and 192,000 Hz. They check the embedded samples against the WAV, run the WebAssembly kernel against the native renderer, then measure pitch at both ends of the browser effect after a loop wrap. At 44.1 kHz and above the test tone is 16 kHz. The lower rates use a 1 kHz tone. A separate case forces 96 kHz buffer rejection and runs the fallback through a 44.1 kHz context.

On Apple Silicon macOS, Parallax had the largest absolute sample difference at 2.35 × 10⁻⁵ and an RMS error of 6.56 × 10⁻⁸. The other seven plugins each differed by at most 8.95 × 10⁻⁸. Glass differed from a 2,048-sample delayed copy by at most 2.39 × 10⁻⁷ across the bypass test. Native floating-point instructions and math libraries can differ from WebAssembly. The comparisons use the raw kernel before the listening clamp and gain. Headless Chromium 156 and WebKit 27.2 both used the AudioWorklet from disk with no external requests. These tests cover browser engines and graph output. They do not exercise physical speakers or the Safari application.

## Offline throughput

Run `python3 -B web/test.py --bench` to measure each verified plugin. Add `--browser` to run the separate browser checks in the same invocation. The benchmark requires Node with `structuredClone`.

The table shows multiples of real time on an Apple M5 Pro running Node 26.15.0. Each mode processes the 10-second stereo demo in 128-frame blocks at 48 kHz with default plugin settings. After one warmup pass the script reports the median of seven passes. A score of 100× corresponds to processing ten seconds of audio in 100 ms.

| Plugin | Meters only | Meters + raw stereo | Meters + spectrum |
| --- | ---: | ---: | ---: |
| Parallax | 366.9× | 312.4× | 126.8× |
| Pulse at 96 BPM | 1,508.0× | 1,050.4× | 181.2× |
| Ember | 152.8× | 144.8× | 88.4× |
| Lumen | 155.3× | 146.9× | 92.1× |
| Trim | 2,280.6× | 1,409.5× | 212.0× |
| NumericState | 1,731.5× | 1,191.4× | 201.3× |
| MathProbe | 365.2× | 332.9× | 138.5× |
| Glass | 368.3× | 330.5× | 141.9× |

The timed path includes the WebAssembly kernel, preview engine, 30 meter snapshots per second, structured cloning and the local editor bridge. The raw stereo mode includes chronological channel copies for `Wave.onAudio`. The spectrum mode includes the input and output FFTs for `Wave.onSpectrum`. Node runs the producer and consumer synchronously. Browser scheduling, audio hardware, painting and custom editor drawing are outside the measurement. Device latency and glitch rates require separate testing.
