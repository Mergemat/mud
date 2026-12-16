# Play a Wave effect offline

From the repository root, build the example and open the resulting HTML file directly in Safari or Chrome.

```sh
./wave web examples/Parallax.wave --out out/Parallax.html
```

Copy just that file to another computer. It contains the editor, a ten-second stereo demo, the compiled DSP and the player. Playback needs no server, browser extension, network connection or installed Wave tools. To embed a different loop, pass `--input path/to/loop.wav` at build time. The CLI expects 48 kHz and converts its supported WAV formats to stereo float32. Keep loops short. Each second of uncompressed stereo audio adds about 500 KiB to the HTML after base64 encoding.

## Listening

- **Play** starts audio on a user gesture. **Pause** freezes the loop and effect state. Press Play to resume. The waveform shows the source and the moving line shows the loop position.
- **Bypass** crossfades to the original signal over 8 ms. The effect keeps running so its delay lines and modulation stay current.
- **Load audio** selects a local file using the browser's audio decoder. The new source starts paused and loops when played. The return button restores the embedded loop. Neither action changes the saved HTML. Unsupported files leave the previous clip available.
- **Output gain** starts at −12 dB and goes up to 0 dB. The left endpoint mutes. Gain changes fade over 12 ms. Use Tab to reach the controls, Space or Return on buttons and arrow keys on the gain slider.

The player silences non-finite samples and clamps each channel to ±1 before the listening gain, including in bypass. Editor meters show this signal before attenuation. Keep the device volume low for the first listen. For measurements or unclipped float output, use `./wave render`.

## Build from an emitted plugin

```sh
./wave emit examples/Parallax.wave --out out/generated
./wave generate demo --seconds 10 --amp 0.45 --out out/loop.wav
web/build.sh "$PWD/out/generated" "$PWD/out/loop.wav" "$PWD/out/Parallax.html"
```

The entry point is `web/build.sh GEN_DIR SOURCE_WAV OUTPUT_HTML`. Use absolute paths. The input directory must contain matching `kernel.hpp`, `metadata.json` and self-contained `editor.html` from the same emit. The low-level builder accepts stereo 48 kHz IEEE float32 WAVs, including extensible float WAV. It writes the HTML atomically and returns nonzero on failure.

The builder uses Python 3, curl and tar. On first use it downloads [WASI SDK 27.0](https://github.com/WebAssembly/wasi-sdk/releases/tag/wasi-sdk-27), verifies the host archive against a pinned SHA-256 digest and extracts it under `.tools/web/`. Nothing is installed globally. To prepare the SDK while online, run `python3 -B web/sdk.py`. Subsequent builds reuse the local compiler. Node and Playwright are only used for verification.

## Runtime

The C++ wrapper compiles the emitted header as a WebAssembly reactor. There are no JavaScript DSP replacements or required WASI imports. The player compiles the module once on the main thread. An AudioWorklet instantiates it and calls `prepare` at the actual audio context rate before taking views of the module's memory. It stages planar stereo in fixed-size buffers and splits larger render quanta as necessary. An inline `data:` module works with local file origins. If the browser blocks worklets, a compatibility path runs the same module through a 1,024-frame ScriptProcessor where available. That path has more latency and can glitch under UI load.

An iframe with `srcdoc` preserves the editor's own document, CSS and viewport. The page exposes the same `window.Wave` object. It sends changed values in declaration order and returns current values, stereo peaks and a 256-sample mono trace via `Wave.receive`. Metering runs at about 30 Hz with at most one frame awaiting acknowledgement. A delayed meter uses the current editor values, so it cannot rewind edits. The preview's content policy allows embedded scripts and data assets and blocks external resource loads. Use trusted, self-contained editors.

## Verification

With the release CLI built, run either command from the repository root.

```sh
python3 -B web/test.py
python3 -B web/test.py --browser
```

The first command uses Node to run the WebAssembly bytes extracted from each HTML file. It compares 480,000 stereo frames per plugin against the native C++ renderer at 48 kHz with 128-frame blocks. Parallax and Trim include sample-offset parameter changes. NumericState exercises stereo state without parameters. MathProbe uses the math library and two 60-second delay buffers. The tests also cover reset, memory stability, output protection, meter back pressure, reproducible builds and preservation of the previous page on invalid input.

The second command adds headless Chromium and WebKit using Playwright Core 1.64.0 and its pinned browser builds under `.tools/web/`. Initial tool downloads need a connection. The tests open `file:` URLs with networking disabled, measure audio through a silent test sink, edit the real bridge, load a short 44.1 kHz mono WAV, and check transport state, gain, bypass, fallback audio and small-screen layout. They do not change system volume.

On Apple Silicon macOS the measured maximum absolute sample differences were 2.24 × 10⁻⁵ for Parallax, 3.73 × 10⁻⁹ for Trim, zero for NumericState and 2.98 × 10⁻⁸ for MathProbe. Parallax RMS error was 5.98 × 10⁻⁸. Native floating-point instructions and math libraries can differ from WebAssembly. The comparisons use the raw kernel before the listening clamp and gain. Headless Chromium 156 and WebKit 27.2 both used the AudioWorklet from disk with no external requests. These tests cover browser engines and graph output. They do not exercise physical speakers or the Safari application.
