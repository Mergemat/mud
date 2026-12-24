# Native host

The CLI and portable exports use the same JUCE project. See [native builds](../docs/PORTABLE.md) for prerequisites and commands.

`metadata.json` supplies the plugin identity, MIDI settings and DSP library. The generated `plugin.hpp` binds the Blood ABI and embeds the editor. `EditorBridge.js` connects editor gestures and host automation through JUCE’s resource provider.

The common CMake target owns the VST3 and standalone wrappers. Platform files in `platform/` handle the remaining differences.

- Windows loads the native DSP from the module directory when creating a processor. Copy it into the bundle before JUCE scans the VST3 for its manifest.
- Linux hides the linked archive’s symbols to isolate plugins in the same DAW.
- macOS adds AUv2 and restricts exported symbols to the format entry points. Sharing JUCE symbols between plugins can mix their private state.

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
