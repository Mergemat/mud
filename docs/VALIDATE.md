# Check a packaged effect

On macOS, run `wave validate Name.wave` after building a trusted project. The command opens the existing VST3 and AUv2 bundles, renders the same stereo input through each one, and compares both outputs with the current source.

```sh
wave build Name.wave
wave validate Name.wave
wave validate Name.wave --editor --bpm 96
wave validate Name.wave --out dist --json --full
```

`--out` selects the folder containing the two bundles. It defaults to `dist`. A missing product, stale build or failed check returns a nonzero exit code. Rebuild after editing the processor, parameters or view.

Validation leaves the bundles in place. By default it runs headlessly. It needs the macOS compiler tools and the Wave build dependencies. The first check compiles a small JUCE host. Later checks reuse the cached host across projects. Each format runs in a separate process. The AU factory is registered only inside that process and disappears at exit. No DAW or audio device is needed. Use `--bpm` for tempo-synced effects. The native host supplies 120 BPM by default.

## What a pass means

- **Identity and integrity.** The helper verifies each bundle's code signature, vendor (from `wave.json` or `Wave` by default), product name and four-character code, including the AU factory and the VST3 class IDs. It checks that the expected executable is actually loaded. New builds include `Contents/Resources/Wave.json` in the signed resources. This receipt contains hashes of the generated kernel, adapter and editor. A changed view can fail this check even when audio is unchanged. A legacy bundle without a receipt can still pass the audio and host checks. Its editor identity remains unverified.
- **Controls and latency.** Each instance must negotiate stereo float32 audio, expose the declared number of automatable controls with their expected IDs and normalized defaults, and report the exact declared sample latency. The helper checks a second instance after saving state.
- **Audio.** Wave generates 24,000 frames at 48 kHz using the demo phrase, seeded noise in opposite time order on the two channels and a 0.22 impulse at frame zero. The CLI and each wrapper use default controls, blocks of 128 and a final 64-frame block. Comparisons include initial latency and use the original level. A non-finite output or a recovered DSP fault in the CLI reference fails validation. Silent effects and effects identical to the input are valid.
- **State and bypass.** The helper writes the endpoint farther from each default, processes one block, saves state and restores it into a fresh instance. It checks each recalled value. An effect with no controls must still provide a state record. The helper then enables native bypass, checks every output sample against dry input delayed by the declared latency, and disables bypass. Zero-control Audio Units use Apple's bypass property directly.

PCM error is measured over both channels in linear full-scale units. For the default render, maximum absolute error must be at most `2e-5 × max(1, reference peak)`, and RMS error at most `2e-6 × max(1, reference RMS)`. Bypass requires zero numerical error. Control defaults use an absolute tolerance of `2e-6` and recalled values use `2e-5` in normalized units.

The validator matches the host automation ID to the stable Wave identifier. It checks the host display name separately against the optional quoted label. A label change requires a rebuild. It leaves state lookup and MIDI-free automation binding unchanged.

## Check the packaged editors

`--editor` adds a separate, cached host that opens each bundle's actual WKWebView in a hidden window. It requires a graphical macOS session and runs the project's JavaScript. Use it only on trusted builds. All processing uses in-memory samples with media playback suspended in the view.

The host opens a fresh instance, subscribes to the public `Wave` API and checks the effect identity, parameter IDs and tempo. For an effect with controls, it automates the first parameter at sample 8192 to the endpoint farther from the default. At sample 16384 it drives the opposite endpoint through `Wave.begin`, `Wave.set` and `Wave.end`. Both directions must update the recipient. The host checks gesture notifications and compares all 24,000 stereo frames against a second render with the same changes. A parameterless plugin skips the gestures.

The host compares all 4096 samples on each dry and wet channel from `Wave.onAudio` byte for byte, including latency compensation. It checks the input, output and change from `Wave.onSpectrum` at bins 64, 1365 and 1536 against an independent Hann-windowed DFT within 0.001 dB. It then engages bypass during processing, checks the delayed output and displayed alignment, and reopens the editor to verify the last value.

```sh
wave validate Name.wave --editor --json --fields vst3.editor.ok,au.editor.ok
wave validate Name.wave --editor --json --fields vst3.editor,au.editor --budget 2048
```

If validation reports unexpected plugin exports, rebuild with the current `wave build`. Older bundles can expose private JUCE symbols that conflict with the host's copy of the library.

For an exported HTML player use `wave validate Name.wave --web Name.html`. See [WebAudio verification](WEB.md) for WAV import, offline playback and custom editor tests with `--play --script check.js`.

## Machine-readable results

Use `--json --full` for the complete report. The top level includes `name`, `code`, `rate`, `block`, `frames`, `latency_samples`, `parameters`, `reference`, `compiled_probe`, `seconds` and `ok`. The `vst3` and `au` objects include these fields.

| Field | Meaning |
| --- | --- |
| `receipt` | Build identity verified against generated source hashes |
| `finite`, `state`, `bypass` | Output, state recall and native bypass checks passed |
| `max_abs`, `rms` | Peak and RMS error against the CLI render |
| `frame`, `channel` | Zero-based position of peak error, both zero for an exact match |
| `load_ms`, `render_ms`, `elapsed_ms` | First load, one default rendering pass and entire format subprocess |
| `state_bytes` | Size of the saved host state |
| `editor.ok`, `editor.tempo`, `editor.bypass`, `editor.reopened` | Optional packaged editor checks |
| `editor.parameter`, `editor.host_to_editor`, `editor.editor_to_host` | Tested ID and control results, all null when there are no controls |
| `editor.automation_max_abs`, `editor.automation_rms` | PCM errors against the automated render |
| `editor.audio_frames`, `editor.spectrum_max_db` | Verified history length per channel and worst error across the three frequency bins |

`seconds` measures the packaging checks and host runs, including any first-time host compilation. The CLI generates the independent reference before this timer starts. Use `wave bench` for repeated timing measurements.

## Scope and regression tests

Validation executes native code. Only check trusted products. Ad hoc signing detects changed bundle contents and does not authenticate a publisher. The optional editor check exercises the public bridge. It does not click custom controls or judge their appearance. These checks cannot establish real-time deadlines, live tail restoration, system-wide AU discovery or compatibility with a particular DAW. The standalone app is outside this check.

From a provisioned checkout with a current release CLI and a graphical macOS session, run `python3 -B host/test_validate.py`. The tests use temporary product folders and the local build cache. They cover silent, nonlinear delay, oversampled and spectral plugins, including the 8192-point transform with 8192 samples of latency in ordinary mode and 8448 with `spread`. They also deliberately change source, view, signature, identity, latency, controls and reference samples to verify failure reporting. Use `WAVE_BIN` and `WAVE_TOOLS_DIR` to select a specific CLI and SDK.
