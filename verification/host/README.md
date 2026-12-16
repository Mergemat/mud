# Black-box host check for Parallax

Run on Apple Silicon macOS from the Wave project root. This uses Python 3, Command Line Tools, the project's `.tools/JUCE` checkout with `juce_audio_processors_headless`, and `.tools/py/bin/{cmake,ninja}`. The probe only links JUCE hosting and audio file modules. It never opens an editor, DAW or audio device.

## Run

With the plug-ins already built in `dist/` and the matching user AU registered, run both formats with one command.

```sh
verification/host/run.py
```

The default loads `dist/Parallax.vst3` directly and asks macOS for `aufx Wprx Wave`. It requires `~/Library/Audio/Plug-Ins/Components/Parallax.component`, checks its executable's SHA-256 against `dist/Parallax.component`, and verifies the expected binary is mapped into the host. Use `--installed-au PATH` to name a differently located registered bundle. An absent or stale AU fails this check. The runner never copies bundles into a plug-in directory or modifies the system registry.

To test both package files before installation, select the process-local AU mode explicitly.

```sh
verification/host/run.py --local-au
```

This resolves the AUv2 factory declared in the packaged Info.plist and uses `AudioComponentRegister` inside the probe process only. The probe checks which component macOS selected. This mode leaves system discovery untested and is never an automatic fallback.

Use `--format vst3` or `--format au` to isolate a format, or `--build-only` to compile the probe without running Wave. Override `--dist`, `--source` or `--wave` to point to a different build directory, Parallax source or CLI. The defaults are `dist`, `examples/Parallax.wave` and `./wave`.

## What is measured

The runner checks the six declared IDs, units, limits and defaults against `./wave inspect --json --full`. It creates two independent stereo IEEE float32 inputs, each about 1.5 seconds long.

| Input | Rate | Block | Left | Right | Automation frame |
| --- | ---: | ---: | --- | --- | ---: |
| Impulse | 48,000 Hz | 257 | +0.75 at frame 0 | −0.5 at frame 173 | 23,901 |
| Tone | 44,100 Hz | 128 | 997 Hz at 0.31 | 1,511 Hz at 0.23, phase +0.37 radians | 22,016 |

The tones stop after one second to expose the delay tail. Each input ends in a 17-frame block with a distinct final sample on each channel. Frames and channels in the JSON report are zero-based.

Each format and stimulus runs in its own process. The probe checks stereo negotiation, automatable parameters, unique host IDs that persist across instances and processes, and normalized defaults within `1e-6`. It supplies six different normalized values corresponding to the following edit in physical units.

```text
time=132.5  feedback=0.6825  tone=4725  drift=4.5  drive=9  mix=0.625
```

1. Render fresh defaults, all controls at minimum, all controls at maximum, the edit from the first block, and a transition from defaults at the indicated block boundary. The references use the same WAV and block size through `./wave render`, with repeated `--set` or `--at` arguments.
2. Save the edited plug-in state, change every control and process a block, then restore and check all values. Recreate the instance, restore without any manual parameter writes, and compare its audio to both the edited CLI reference and the live edited output.
3. Enable the native VST3 bypass parameter or AU bypass property and keep calling normal processing. Require sample-for-sample dry output, then disable bypass and confirm processing resumes.

The host compares both channels directly without alignment, gain adjustment or trimming. Each CLI comparison must have maximum absolute error at most `2e-6` and RMS error at most `2e-7` in linear full-scale units. Recall versus live, minimum mix versus input and bypass versus input require zero numerical error. Non-finite samples, unexpected dimensions, failed host checks or nonzero Wave DSP fault counts fail the run.

## Evidence and scope

Exit status 0 means all requested checks passed. The JSON on stdout includes `ok`, `errors`, bundle paths, hashes and the `artifacts` directory. Build progress goes to stderr. Each run has its own `.tools/hostqa/run-*/` containing `report.json`, inspection metadata, input and reference WAVs, Wave render responses, and per-format jobs and output WAVs. The host build and offline kernel cache are under `.tools/hostqa/`. The normal `./wave` launcher may first refresh its own CLI build.

These checks cover synchronous stereo float processing and parameter recall across fresh instances. They do not test editor behavior, real-time deadlines, sample-offset automation within a host block, restoring a live delay line, or a DAW session. Wave and the products share a DSP kernel, so matching PCM establishes host parity. Independent DSP accuracy tests and native format validators remain separate checks.
