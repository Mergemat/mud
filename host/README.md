# Native host

The Rust compiler and offline rendering library work independently of JUCE.
This directory uses JUCE 8 for the macOS AUv2, VST3 and standalone adapters.
The DSP is the same generated `kernel.hpp` used by the renderer. The editor and
its scripts are embedded in `plugin.hpp`. Neither header is needed after a
product has been built.

## Build and verify

From the repository root with the build dependencies provisioned, run

```sh
python3 host/test_build.py
./wave build examples/Parallax.wave --out dist
host/check-bridge.sh Parallax Wprx reports/native-editor.png
```

The optional screenshot captures the actual native WKWebView. This check
requires a graphical macOS session. It uses an offscreen panel and opens no
audio device. It reuses the cached build matching the name and code. Rebuild
before checking a source change. The check is separate from loading the final
bundles in a host or validator.

The bridge probe checks ID-based recall after reordering the saved values and
rejects malformed state and unrelated product codes. It opens and closes the
editor twice, verifies the public Wave API receives native state, and exercises
a complete browser gesture followed by host automation. It also verifies that
closing the editor during a drag ends the gesture. For a processor with no
parameters it reports `parameter_roundtrip: false`. It compares the first 512 frames at
48 kHz against the two browser peaks and all 256 waveform values within
1e-6 absolute or relative tolerance. If that interval is silent it reports
`signal_verified: false` because an unchanged silent meter is intentionally
suppressed. A second pass stalls the message loop to fill the display queue and
checks 512 blocks of 128 samples for C++ heap allocations during processBlock.
The self-tested counter covers ordinary, array and over-aligned operator new
on the calling thread. It cannot observe direct malloc calls, allocations on
other threads or host wrapper allocations outside the processor callback.

## Boundaries

- Parameters use their declared IDs, a linear host range and physical values in
  state. The editor can choose any mapping from a gesture to a physical value.
  A versioned WaveState XML document stores parameter values by ID, along with
  the plugin code. Delay memory and temporary UI state are intentionally omitted.
- At the start of each block the processor copies the atomic parameters into a
  fixed array. Sample smoothing runs inside the generated kernel. Mono and
  stereo layouts require matching input and output channel counts.
- Stereo output peaks and a decimated mono trace move through a bounded
  single-producer/single-consumer FIFO. The UI refreshes at up to 30 Hz and may
  drop visual frames while busy. Use the lab for audio analysis.
- The native browser loads its embedded page from the JUCE resource provider
  and restricts navigation to that document. Custom views run JavaScript.
  Build and open only trusted views. The browser is outside the audio callback.

## Developer builds

The CLI invokes `scripts/build-plugin.sh GEN_DIR NAME CODE OUT_DIR`.
An advisory lock serializes builds for a product. Unchanged headers retain
their modification times so DSP and editor edits reuse compiled JUCE modules.
Artifacts are staged and locally signed before replacing matching bundles.
The script does not install into the system or user plug-in directories.
Distribution signing and notarization are separate steps.

`WAVE_TOOLS_DIR` defaults to `.tools` in the project. `WAVE_JUCE_DIR` overrides
the JUCE checkout. CMake and Ninja are located in `.tools/py/bin` or PATH.
`WAVE_JOBS` controls build parallelism and defaults to six.
Native logs live under `.tools/native/CHECKOUT/NAME-CODE/` as `build.log` and
`bridge.log`. Worktrees can share the same tools. Each CMake cache is keyed
by the resolved source root. Run `python3 host/build.py cache Parallax Wprx`
to locate the current checkout's native build directory.

Review the [JUCE licensing terms](https://github.com/juce-framework/JUCE/blob/677fe413279636cbd764e2a4a1b9a266e390c489/LICENSE.md)
before distributing a compiled product.
