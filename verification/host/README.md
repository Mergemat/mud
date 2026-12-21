# Black-box host checks for packaged examples

For CPU time and deadline measurements with up to 40 simultaneous plugins, see the [serial host benchmark](CHAIN.md).

Run on Apple Silicon macOS from the MUD project root. This uses Python 3, Command Line Tools, the project's `.tools/JUCE` checkout with `juce_audio_processors_headless`, and `.tools/py/bin/{cmake,ninja}`. The probe only links JUCE hosting and audio file modules. It never opens an editor, DAW or audio device.

## Run

With the plug-ins already built in `dist/` and the matching user AU registered, run both formats with one command.

```sh
verification/host/run.py
verification/host/run.py --plugin BandCut
```

The default loads `dist/Parallax.vst3` directly and asks macOS for `aufx Wprx MudA`. It requires `~/Library/Audio/Plug-Ins/Components/Parallax.component`, checks its executable's SHA-256 against `dist/Parallax.component`, and verifies the expected binary is mapped into the host. BandCut uses `aufx Wbct MudA` and the corresponding BandCut bundles. Use `--installed-au PATH` to name a differently located registered bundle. An absent or stale AU fails this check. The runner never copies bundles into a plug-in directory or modifies the system registry.

To test both package files before installation, select the process-local AU mode explicitly.

```sh
verification/host/run.py --local-au
verification/host/run.py --plugin BandCut --local-au
verification/host/run.py --plugin Ember --local-au
verification/host/run.py --plugin Pulse --local-au
```

This resolves the AUv2 factory declared in the packaged Info.plist and uses `AudioComponentRegister` inside the probe process only. The probe checks which component macOS selected. This mode leaves system discovery untested and is never an automatic fallback.

Use `--format vst3` or `--format au` to isolate a format, or `--build-only` to compile the probe without running MUD. Override `--dist`, `--source` or `--mud` to point to a different build directory, matching source or CLI. The defaults are `dist`, `tests/plugins/<plugin>.mud` and `./mud`. An explicit `--source tests/plugins/BandCut.mud` also selects BandCut unless `--plugin` overrides it.

### Registered validation

The separate `scripts/check-au.py --plugin BandCut` helper temporarily copies the BandCut component into the current user's Components folder for `auval` and the registered host checks. The default product is Parallax. Add `--pluginval` to run pluginval as well. The helper refuses to replace a different component and preserves a pre-existing identical one. Run `python3 verification/host/test_registration.py` for the filesystem and command-routing tests using simulated validators and temporary folders only.

## What is measured

The runner independently checks the expected latency, declared parameter IDs, units, limits and defaults against `./mud inspect --json --full`. It creates two independent stereo IEEE float32 inputs, each about 1.5 seconds long.

| Input | Rate | Block | Left | Right | Automation frame |
| --- | ---: | ---: | --- | --- | ---: |
| Impulse | 48,000 Hz | 257 | +0.75 at frame 0 | −0.5 at frame 173 | 23,901 |
| Tone | 44,100 Hz | 128 | 997 Hz at 0.31 | 1,511 Hz at 0.23, phase +0.37 radians | 22,016 |

BandCut and Ember's impulse inputs also contain two 250 ms tone bursts starting at 62.5 and 625 ms. They excite the detector before and after automation. The left burst is 3,200 Hz at 0.21 and the right burst is 2,218.75 Hz at 0.17 with a phase offset of 0.35 radians. A broadband impulse alone has a flat spectrum.

Pulse runs both inputs twice. One pair runs without host tempo. JUCE's AU
host normally synthesizes a tempo of 120 BPM when its playhead is absent,
so the probe clears the AU host callbacks for the unsynced run. The second
pair uses a playing transport at 96 BPM. The manual time and synced time
differ in this test. Both modes use the same control values as the CLI.

The continuous tones stop after one second to expose the delay tail. Each input ends in a 17-frame block with a distinct final sample on each channel. Frames and channels in the JSON report are zero-based.

Each format and stimulus runs in its own process. The probe checks stereo negotiation, automatable parameters, unique host IDs that persist across instances and processes, and normalized defaults within `1e-6`. It supplies the following edits in physical units, converted to normalized values for the host.

```text
Parallax  time=132.5  feedback=0.6825  tone=4725  drift=4.5  drive=9  mix=0.625
BandCut     depth=18  focus=2218.75  span=3.21875  sensitivity=0.875  release=271.875  mix=0.5
Ember     drive=18.75  bias=-0.3  mix=0.375  trim=-5.25
Pulse     ratio=0.59375  manual=258.75  feedback=0.54  mix=0.625
```

1. Render fresh defaults, all controls at minimum, all controls at maximum, the edit from the first block, and a transition from defaults at the indicated block boundary. The references use the same WAV and block size through `./mud render`, with repeated `--set` or `--at` arguments.
2. Save the edited plug-in state, change every control and process a block, then restore and check all values. Recreate the instance, restore without any manual parameter writes, and compare its audio to both the edited CLI reference and the live edited output.
3. Enable the native VST3 bypass parameter or AU bypass property and keep calling normal processing. Require sample-for-sample dry output at the declared latency, then disable bypass and confirm processing resumes.
4. For BandCut and Ember, switch to bypass for one block, resume for two, then enter bypass again for longer than the reported latency. Compare every sample in the resulting file to a separate uninterrupted wet render with the bypass intervals replaced by delayed input. This catches both dropped samples on entry and stale overlap on resume.
5. For BandCut and Ember AUv2, issue `AudioUnitReset` immediately after entering bypass, again during active processing and after recalling a saved bypass state. Each reset must clear the pipeline. The probe reads the bypass property directly from the Audio Unit.

Ember's minimum setting applies −24 dB of trim with an oversampling filter. It is compared to the CLI render. The other effects also check minimum against the independently delayed input. All four check native bypass against that dry reference.

The host compares both channels against CLI renders directly without alignment, gain adjustment or trimming. The independent dry reference delays input by exactly the expected latency (Parallax and Pulse 0, Ember 72, BandCut 1,024 samples at 48 kHz) and pads the start with zeros. Each CLI comparison must have maximum absolute error at most `2e-6` and RMS error at most `2e-7` in linear full-scale units. The same tolerances apply to BandCut's unity spectral mask because the FFT and overlap-add introduce rounding. Recall versus live, Parallax minimum mix versus dry, all bypass comparisons, transitions and explicit reset checks require zero numerical error. Non-finite samples, unexpected dimensions, failed host checks or nonzero MUD DSP fault counts fail the run.

## Evidence and scope

Exit status 0 means all requested checks passed. The JSON on stdout includes `ok`, `errors`, bundle paths, hashes and the `artifacts` directory. Build progress goes to stderr. Each run has its own `.tools/hostqa/run-*/` containing `report.json`, inspection metadata, input and reference WAVs, MUD render responses, and per-format jobs and output WAVs. The host build and offline kernel cache are under `.tools/hostqa/`. The normal `./mud` launcher may first refresh its own CLI build.

These checks cover synchronous stereo float processing and parameter recall across fresh instances. They do not test editor behavior, real-time deadlines, sample-offset automation within a host block, restoring a live delay line, or a DAW session. MUD and the products share a DSP kernel, so matching PCM establishes host parity. Independent DSP accuracy tests and native format validators remain separate checks.

## Parameterless monitor

`verification/host/run.py --local-au --plugin Trace` checks identity,
state recall, bypass and resume on both formats with dry sample references.
A parameterless AU can omit the host's proxy bypass parameter. The probe
sets and reads the native AU bypass property directly. Transparency alone
could hide a broken toggle. See [Trace](../trace/README.md) for the
separate live editor checks.

## Automation, bus and sample regression tests

Run these macOS checks from the repo root with a freshly built CLI. They open local products without installing them. The media test writes a 48 MB mono WAV in a disposable directory.

```sh
set -eu
qa=$(mktemp -d)
for name in Curves Wide Stems; do
    target/debug/mud build "verification/host/$name.mud" --out "$qa/plugins"
done
target/debug/mud emit verification/host/Media.mud --out "$qa/media"
cmake -S verification/host -B "$qa/build" -G Ninja -DJUCE_DIR="$PWD/.tools/JUCE" -DMUD_MEDIA_DIR="$qa/media"
cmake --build "$qa/build" --target mud-vst3-automation mud-au-automation mud-surround-qa mud-media-qa
"$qa/build/mud-vst3-automation" "$qa/plugins/Curves.vst3"
"$qa/build/mud-au-automation" "$qa/plugins/Curves.component/Contents/MacOS/Curves"
"$qa/build/mud-surround-qa" "$qa/plugins/Wide.vst3" "$qa/plugins/Stems.vst3"
"$qa/build/mud-media-qa" "$(mktemp -d "$qa/audio.XXXXXX")"
```
