# Check a packaged effect

On macOS, run `wave validate Name.wave` after building a trusted project. The command opens the existing VST3 and AUv2 bundles, renders the same stereo input through each one, and compares both outputs with the current source.

```sh
wave build Name.wave
wave validate Name.wave
wave validate Name.wave --out dist --json --full
```

`--out` selects the folder containing the two bundles. It defaults to `dist`. A missing product, stale build or failed check returns a nonzero exit code. Rebuild after editing the processor, parameters or view.

Validation leaves the bundles in place. It opens no editor, DAW or audio device. It needs the macOS compiler tools and the Wave build dependencies. The first check compiles a small headless JUCE host. Later checks reuse the cached host across projects. Each format runs in a separate process. The AU factory is registered only inside that process and disappears at exit.

## What a pass means

- **Identity and integrity.** The helper verifies each bundle's code signature, product name and four-character code, including the AU factory and the VST3 class IDs. It checks that the expected executable is actually loaded. New builds include `Contents/Resources/Wave.json` in the signed resources. This receipt contains hashes of the generated kernel, adapter and editor. A changed view can fail this check even when audio is unchanged. A legacy bundle without a receipt can still pass the audio and host checks. Its editor identity remains unverified.
- **Controls and latency.** Each instance must negotiate stereo float32 audio, expose the declared number of automatable controls with their expected IDs and normalized defaults, and report the exact declared sample latency. The helper checks a second instance after saving state.
- **Audio.** Wave generates 24,000 frames at 48 kHz using the demo phrase, seeded noise in opposite time order on the two channels and a 0.22 impulse at frame zero. The CLI and each wrapper use default controls, blocks of 128 and a final 64-frame block. Comparisons include initial latency and use the original level. A non-finite output or a recovered DSP fault in the CLI reference fails validation. Silent effects and effects identical to the input are valid.
- **State and bypass.** The helper writes the endpoint farther from each default, processes one block, saves state and restores it into a fresh instance. It checks each recalled value. An effect with no controls must still provide a state record. The helper then enables native bypass, checks every output sample against dry input delayed by the declared latency, and disables bypass. Zero-control Audio Units use Apple's bypass property directly.

PCM error is measured over both channels in linear full-scale units. For the default render, maximum absolute error must be at most `2e-5 × max(1, reference peak)`, and RMS error at most `2e-6 × max(1, reference RMS)`. Bypass requires zero numerical error. Control defaults use an absolute tolerance of `2e-6` and recalled values use `2e-5` in normalized units.

The validator matches the host automation ID to the stable Wave identifier. It checks the host display name separately against the optional quoted label. A label change requires a rebuild. It leaves state lookup and MIDI-free automation binding unchanged.

For the browser target use `wave validate Name.wave --web Name.html`. Pass `--play` to exercise the transport and analyzer in a muted WebKit graph. See [WebAudio verification](WEB.md).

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

`seconds` measures the packaging checks and host runs, including any first-time host compilation. The CLI generates the independent reference before this timer starts. Use `wave bench` for repeated timing measurements.

## Scope and regression tests

Validation executes native code. Only check trusted products. Ad hoc signing detects changed bundle contents and does not authenticate a publisher. The check covers a short offline render and control recall. It cannot establish artistic intent, editor behavior, real-time deadlines, live tail restoration, system-wide AU discovery or compatibility with a particular DAW. The standalone app is outside this check.

From a provisioned checkout with a current release CLI, run `python3 -B host/test_validate.py`. The tests use temporary product folders and the local build cache. They cover silent, nonlinear delay and spectral plugins. They also deliberately change source, view, signature, identity, latency, controls and reference samples to verify failure reporting. Use `WAVE_BIN` and `WAVE_TOOLS_DIR` to select a specific CLI and SDK.
