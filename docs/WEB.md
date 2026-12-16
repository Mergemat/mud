# Play a Wave effect offline

From the repository root, build the example and open the resulting HTML file directly in Safari or Chrome.

```sh
./wave web examples/Parallax.wave --out out/Parallax.html
```

Copy just that file to another computer. It contains the editor, a ten-second stereo demo, the compiled DSP and the player. Playback needs no server, browser extension, network connection or installed Wave tools.

To embed a different loop, pass `--input path/to/loop.wav` at build time. The CLI accepts supported mono and stereo WAV formats at integer sample rates from 8,000 to 192,000 Hz. It converts the samples to stereo float32 and keeps the original rate and frame count. Short loops keep the HTML small. After base64 encoding, one second adds about 500 KiB at 48 kHz or 1,000 KiB at 96 kHz.

## Listening

- **Play** starts audio on a user gesture. **Pause** freezes the loop and effect state. Press Play to resume. The waveform shows the source and the moving line shows the loop position.
- **Bypass** crossfades to the original signal over 8 ms. The effect keeps running so its delay lines and modulation stay current. The player delays the dry audio by the kernel's reported latency so a spectral processor remains aligned during this transition.
- **Load audio** selects a local file using the browser's audio decoder. The new source starts paused and loops when played. The return button restores the embedded loop. Neither action changes the saved HTML. Unsupported files leave the previous clip available.
- **Output gain** starts at −12 dB and goes up to 0 dB. The left endpoint mutes. Gain changes fade over 12 ms. Use Tab to reach the controls, Space or Return on buttons and arrow keys on the gain slider.

The player silences non-finite samples and clamps each channel to ±1 before the listening gain, including in bypass. The peak meters and scope show this protected signal before attenuation. Keep the device volume low for the first listen. For a complete unclipped float recording, use `./wave render`.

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

For raw samples, `Wave.onAudio(fn)` delivers the same time span as `{ rate, input: [left, right], output: [left, right], discontinuity, stopped }`. Each channel is a 4,096-sample Float32Array, oldest first. Both APIs compare the latency-aligned dry signal against the selected wet or bypass signal **before** the listening clamp and output gain. Spectrum levels can therefore exceed 0 dBFS. The snapshots can overlap or skip samples and are intended for display.

The first subscriber to either API enables one shared 64 KiB stereo history. The last unsubscribe stops capture and transmission. The first snapshot after starting or resuming is flagged `discontinuity` and pads unavailable history with silence. Pausing sends a final silent snapshot marked `stopped` if the display had received data. The editor computes FFTs only when a spectrum listener is present.

## Build from an emitted plugin

```sh
./wave emit examples/Parallax.wave --out out/generated
./wave generate demo --seconds 10 --amp 0.45 --out out/loop.wav
web/build.sh "$PWD/out/generated" "$PWD/out/loop.wav" "$PWD/out/Parallax.html"
```

The entry point is `web/build.sh GEN_DIR SOURCE_WAV OUTPUT_HTML`. Use absolute paths. The input directory must contain matching `kernel.hpp`, `metadata.json` and self-contained `editor.html` from the same emit. The low-level builder accepts stereo IEEE float32 WAVs at 8–192 kHz, including extensible float WAV. It writes the HTML atomically and returns nonzero on failure.

The builder uses Python 3, curl and tar. On first use it downloads [WASI SDK 27.0](https://github.com/WebAssembly/wasi-sdk/releases/tag/wasi-sdk-27), verifies the host archive against a pinned SHA-256 digest and extracts it under `.tools/web/`. Nothing is installed globally. To prepare the SDK while online, run `python3 -B web/sdk.py`. Subsequent builds reuse the local compiler. Node and Playwright are only used for verification.

## Runtime

The embedded loop uses its recorded rate for the Web Audio `AudioBuffer`. The browser converts playback to the live audio context rate, which the player requests at 48 kHz and otherwise leaves at the browser default. The kernel and live FFT always use the actual context rate. If the browser rejects a source rate, the player keeps the samples in a 48 or 44.1 kHz buffer and scales `playbackRate` by the source-to-buffer rate ratio. The pitch and loop duration stay the same. For offline measurements at the exact source rate, use `./wave render`.

The C++ wrapper compiles the emitted header as a WebAssembly reactor. There are no JavaScript DSP replacements or required WASI imports. The player compiles the module once on the main thread. An AudioWorklet instantiates it and calls `prepare` at the actual audio context rate before taking views of the module's memory. It stages planar stereo in fixed-size buffers and splits larger render quanta as necessary. An inline `data:` module works with local file origins. If the browser blocks worklets, a compatibility path runs the same module through a 1,024-frame ScriptProcessor where available. That path has more latency and can glitch under UI load.

An iframe with `srcdoc` preserves the editor's own document, CSS and viewport. The page exposes the same `window.Wave` object. It sends changed values in declaration order and returns current values, stereo peaks and a 256-sample mono trace via `Wave.receive`. Metering runs at about 30 Hz with at most one frame awaiting acknowledgement. A delayed meter uses the current editor values, so it cannot rewind edits. The preview's content policy allows embedded scripts and data assets and blocks external resource loads. Use trusted, self-contained editors.

## Verification

With the release CLI built, run the verification commands from the repository root.

```sh
python3 -B web/test.py
python3 -B web/test.py --browser
```

The first command uses Node to run the WebAssembly bytes extracted from each HTML file. It compares 480,000 stereo frames per plugin against the native C++ renderer at 48 kHz with 128-frame blocks. Parallax and Trim include sample-offset parameter changes. NumericState exercises stereo state without parameters. MathProbe uses the math library and two 60-second delay buffers. Glass uses a unity spectral mask to test the 2,048-sample delay, including both bypass transitions. The tests also cover reset, memory stability, output protection, meter back pressure, history wraparound and subscriber changes, a 16 kHz context rate, reproducible builds and preservation of the previous page on invalid input.

The second command adds headless Chromium and WebKit using Playwright Core 1.64.0 and its pinned browser builds under `.tools/web/`. Initial tool downloads need a connection. With the toolchain cached, set `PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1` to skip the browser installer. The tests open `file:` URLs with networking disabled, measure audio through a silent test sink, edit the real bridge, load a short 44.1 kHz mono WAV, and check transport state, gain, bypass, fallback audio and small-screen layout. A 16 kHz stereo tone with unequal, opposite-polarity channels verifies full-rate FFT bins, unclipped raw samples, gain and bypass, live subscriptions and pause/resume. The tests do not change system volume.

The rate tests embed 200 ms loops at 8,000, 12,345, 44,100, 48,000, 96,000 and 192,000 Hz. They check the embedded samples against the WAV, run the WebAssembly kernel against the native renderer, then measure pitch at both ends of the browser effect after a loop wrap. At 44.1 kHz and above the test tone is 16 kHz. The lower rates use a 1 kHz tone. A separate case forces 96 kHz buffer rejection and runs the fallback through a 44.1 kHz context.

On Apple Silicon macOS the measured maximum absolute sample differences were 2.35 × 10⁻⁵ for Parallax, 3.73 × 10⁻⁹ for Trim, zero for NumericState, 2.98 × 10⁻⁸ for MathProbe and 8.94 × 10⁻⁸ for Glass. Parallax RMS error was 6.57 × 10⁻⁸. Glass differed from a 2,048-sample delayed copy by at most 2.39 × 10⁻⁷ across the bypass test. Native floating-point instructions and math libraries can differ from WebAssembly. The comparisons use the raw kernel before the listening clamp and gain. Headless Chromium 156 and WebKit 27.2 both used the AudioWorklet from disk with no external requests. These tests cover browser engines and graph output. They do not exercise physical speakers or the Safari application.

## Offline throughput

Run `python3 -B web/test.py --bench` to measure each verified plugin. Add `--browser` to run the separate browser checks in the same invocation. The benchmark requires Node with `structuredClone`.

The table shows multiples of real time on an Apple M5 Pro running Node 26.15.0. Each mode processes the 10-second stereo demo in 128-frame blocks at 48 kHz with default plugin settings. After one warmup pass the script reports the median of seven passes. A score of 100× corresponds to processing ten seconds of audio in 100 ms.

| Plugin | Meters only | Meters + raw stereo | Meters + spectrum |
| --- | ---: | ---: | ---: |
| Parallax | 356.8× | 319.9× | 128.8× |
| Trim | 1,817.1× | 1,074.3× | 179.0× |
| NumericState | 1,707.3× | 1,167.2× | 195.6× |
| MathProbe | 343.5× | 319.4× | 129.8× |
| Glass | 354.2× | 323.0× | 137.3× |

The timed path includes the WebAssembly kernel, preview engine, 30 meter snapshots per second, structured cloning and the local editor bridge. The raw stereo mode includes chronological channel copies for `Wave.onAudio`. The spectrum mode includes the input and output FFTs for `Wave.onSpectrum`. Node runs the producer and consumer synchronously. Browser scheduling, audio hardware, painting and custom editor drawing are outside the measurement. Device latency and glitch rates require separate testing.
