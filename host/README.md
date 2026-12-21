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
./mud build tests/plugins/Parallax.mud --out dist
./mud validate tests/plugins/Parallax.mud --editor --out dist
host/check-bridge.sh Parallax Wprx reports/native-editor.png
```

Use [packaged validation](../skills/mud/products.md#native-validation) to exercise the shipped AUv2
and VST3 with the same public API as a custom view. The optional `--editor`
check runs both WKWebViews in separate hidden hosts and compares automated
audio against the offline processor. Run `python3 -B host/test_validate.py`
for regression tests using temporary bundles.

The linker exposes only `GetPluginFactory`, `bundleEntry` and `bundleExit` for
VST3, and the AU factory named in `Info.plist` for AUv2. Keep these export lists
when changing CMake options. macOS can merge weak C++ symbols across a host
and plugin that each link JUCE, mixing incompatible static data and crashing
an editor on its first WebKit message. The editor check verifies both export
lists with `nm` before loading each product.

The optional screenshot captures the actual native WKWebView. This check
requires a graphical macOS session. It uses an offscreen panel and opens no
audio device. It reuses the cached build matching the name and code. Rebuild
before checking a source change. The check is separate from loading the final
bundles in a host or validator.

The bridge probe checks ID-based recall after reordering the saved values and
rejects malformed state and unrelated product codes. It opens and closes the
editor twice, verifies the public MUD API receives native state, and exercises
a complete browser gesture followed by host automation. It also verifies that
closing the editor during a drag ends the gesture. For a processor with no
parameters it reports `parameter_roundtrip: false`. After priming the declared
latency, it compares the first 512 frames at 48 kHz against the browser's
two peaks and all 256 waveform values within 1e-6 absolute or relative
tolerance. If the interval is silent, `signal_verified` is false because
the host suppresses repeated silent frames.

The probe also checks the following behavior.

- **Analysis.** `spectrum_verified` compares every sample in four 4096-frame
  histories with the originals, byte for byte. Dry input leads the matching
  output by the reported plugin latency in the host buffers. The browser
  receives both at the same position in its history. The test uses a stereo
  tone with opposing polarities and checks the input, output and difference
  at FFT bin 64 against a direct Hann-windowed DFT within 0.001 dB. It also
  checks subscription cancellation and clearing after the callbacks stop.
  For the maximum delay, the probe switches the live editor to 192 kHz
  before capturing its first aligned window. Other effects use 48 kHz.
  The report records this rate as `history_rate`.
- **Transport.** `queue_verified` covers a muted output with active mono
  input, a sample-rate switch partway through a packet, overflow, visibility,
  the longest supported analysis delay, a 192 kHz burst spanning two updates
  and a concurrent producer and reader.
- **Bypass.** `bypass_verified` checks empty buffers, mono and stereo, repeated
  ring wraps in one callback, exact dry delay and resets. A second instance
  verifies that resuming a delayed effect preserves the wet timeline.
- **Heap.** The probe pauses the message loop and checks 512 blocks of 128
  samples with analysis active, including queue saturation. The allocation
  counter also covers the bypass and transition tests. It counts ordinary,
  array and over-aligned C++ operator new on the calling thread. Direct malloc
  calls, other threads and work outside the processor callback are outside
  its scope.

## Live analysis

The basic meters publish both peaks after each render call. While the editor
is busy, the audio thread accumulates the largest value on each channel and
the latest 256 mono trace points. Two preallocated slots let the message
thread take ownership of a coherent batch in one atomic operation. Closing,
resetting or changing rate invalidates queued readings. A short final block
can update its peaks even if it produces no decimated trace point. The
[meter regression](../verification/host/EDITORS.md#meter-regression) exercises
both packaged formats.

The first `MUD.onAudio(fn)` or `MUD.onSpectrum(fn)` subscriber enables one
shared stream. Call the returned function to unsubscribe. Closing or hiding the
editor stops capture. The normal scope and meters work independently.

The callback copies four full-rate lanes into a preallocated single-producer,
single-consumer queue. It duplicates mono into left and right. Only complete
256-frame packets containing the input and output of the same processing call
are published. The queue holds 32,768 frames. A stalled editor can lose data
without waiting on the audio thread. A packet carries its sample rate and a
segment number, so a reset, overflow or rate change starts a fresh history.

The message thread assembles 4096 frames per lane. For a delayed processor it
holds back the dry input by `latency_samples` and skips the unmatched wet
samples after starting a new segment. The first update after a gap has
`discontinuity: true` and zero padding for missing history. As long as either
input or output has signal, the editor timer runs every 34 ms. Above
96 kHz, active full-rate subscriptions use a 16 ms timer so successive
4,096-frame windows usually overlap even at 192 kHz. `endFrame` counts
aligned pairs in the current segment. A late UI tick may still skip pairs.
The public bridge reports such gaps as `gapFrames` and marks a segment
boundary with `discontinuity`. Above 96 kHz a late update can carry up to
two windows or 50 ms into later ticks, whichever is smaller. Larger backlogs
drain in a single tick to keep the view close to the live signal.
A full silent history or an idle transport clears the display once.

The native `mudState` event carries optional `analysis` data. Its `rate` is
in Hz and `head` is the next write index. `data` is base64 of four planar
4096-frame arrays of little-endian float32 samples in dry left, dry right,
wet left, wet right order. An explicit null clears the display. The browser
unpacks the samples and computes the optional display FFT. This display work
is independent of any FFT used by the effect itself.

## Host latency and bypass

The processor tells JUCE the generated kernel's latency in samples.
Each spectral stage reserves half its largest scaled window.
A 4096-point stage adds 2048 frames at 48 kHz and 4096 at 96 kHz.
Scheduling fits within that delay. The processor reports the total again
when the host changes rate, including compensation for parallel paths.
The editor aligns its input history using this same delay.

During preparation a delayed effect reserves a stereo dry delay and scratch storage.
The dry delay advances on every block. During bypass the processor outputs
delayed input and keeps the wet processor running on scratch data.
This costs DSP time during bypass and permits sample-aligned switching.
A zero-latency effect passes dry audio through during bypass.

An explicit processor reset clears both the wet state and dry delay. The first
`latency_samples` bypass frames after reset contain zeros.

The pinned JUCE AUv2 wrapper calls `Reset` synchronously when an initialized
unit enters bypass. For a delayed AUv2 effect, the adapter supplies a private
`getBypassParameter()` for the wrapper's bypass property. Its atomic flag
identifies that one implicit reset so the delay stays primed. The adapter
clears the flag during initialization and state recall. An explicit
`AudioUnitReset` still clears the pipeline even while bypassed. The property
is serialized in the AU's state and leaves user parameter IDs and count
unchanged. VST3 uses JUCE's regular `processBlockBypassed` path.

When updating JUCE, run `verification/host/run.py --plugin BandCut --local-au`
on newly built bundles. It verifies the wrapper's reset sequence through real
AUv2 bypass transitions, state recall and explicit resets.

## Boundaries

- Parameters use their declared IDs, a linear host range and physical values in
  state. The editor can choose any mapping from a gesture to a physical value.
  A versioned MUDState XML document stores parameter values by ID, along with
  the plugin code. Delay memory and temporary UI state are intentionally omitted.
- At the start of each block the processor copies the atomic parameters into a
  fixed array. Sample smoothing runs inside the generated kernel. Mono and
  stereo layouts require matching input and output channel counts.
- Stereo output peaks and a decimated mono trace move through a bounded
  single-producer/single-consumer FIFO. The UI refreshes at roughly 30 or 60 Hz and may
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

`MUD_TOOLS_DIR` defaults to `.tools` in the project. `MUD_JUCE_DIR` overrides
the JUCE checkout. CMake and Ninja are located in `.tools/py/bin` or PATH.
`MUD_JOBS` controls build parallelism and defaults to six.
Native logs live under `.tools/native/CHECKOUT/NAME-CODE/` as `build.log` and
`bridge.log`. Worktrees can share the same tools. Each CMake cache is keyed
by the resolved source root. Run `python3 host/build.py cache Parallax Wprx`
to locate the current checkout's native build directory.

The first package build stores a private, relocatable JUCE package under
`.tools/native/shared-v1/`. It uses the local JUCE checkout, CMake, Ninja and
AppleClang. No system installation is required. MUD hashes the JUCE source tree,
toolchain identity and build settings, then checks the stored package before use.
A change selects a separate snapshot. A damaged snapshot stops the build with
the exact directory to clear once other builds finish.

Different effects can reuse JUCE objects when the compiler options and Clang's
expanded source match. Each build still emits its own Ninja dependency files.
The effect's DSP, editor, plugin wrappers, name-sensitive modules and compilation
timestamp are built locally. Unrecognized compiler options bypass reuse.
Concurrent builds publish complete files under per-key locks. A damaged object
is rebuilt on demand. To reclaim disk space, remove `.tools/native/` while all
builds are idle. The next build repopulates it.

Run `python3 -B -m unittest host.test_share` to exercise these guards with
small source fixtures. This test uses Clang without compiling JUCE.

Review the [JUCE licensing terms](https://github.com/juce-framework/JUCE/blob/677fe413279636cbd764e2a4a1b9a266e390c489/LICENSE.md)
before distributing a compiled product.
