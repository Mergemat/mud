# Native host

The CLI and portable exports use the same JUCE project. See [native builds](../docs/PORTABLE.md) for prerequisites and commands.

`metadata.json` supplies the plugin identity, MIDI settings and DSP library. The generated `plugin.hpp` binds the Blood ABI. All plugins embed `editor.json` and `presets.json` through JUCE binary data (`MUDScene` and `MUDPresets`). Their native editor uses Metal on macOS or Vulkan 1.1 on Windows and Linux. Vulkan builds require development headers and a loader. See the [shader compiler](../docs/SHADERS.md) for the layer interface.

The common CMake target owns the VST3 and standalone wrappers. Platform files in `platform/` handle the remaining differences.

- Windows loads the native DSP from the module directory when creating a processor. Copy it into the bundle before JUCE scans the VST3 for its manifest.
- Linux hides the linked archive’s symbols to isolate plugins in the same DAW.
- macOS adds AUv2 and restricts exported symbols to the format entry points. Sharing JUCE symbols between plugins can mix their private state.

## Live analysis

The audio thread publishes paired dry and processed samples into a bounded
queue. A native worker tracks meters, signal history and the display FFT.
The editor refreshes from the display clock and drops visual frames when busy.
Shader commands and image uploads run outside the audio callback.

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

When updating JUCE, verify the reset sequence on a freshly built Audio Unit
with nonzero latency. Check bypass transitions, state recall and explicit resets.

## Boundaries

- Parameters use their declared IDs, a linear host range and physical values in
  state. The editor can choose any mapping from a gesture to a physical value.
  DAW session state is serialized as versioned UTF-8 JSON (`mud.state` v1)
  storing live parameter values by stable ID, session data, and informational
  preset provenance/baseline independently of on-disk `.mudpreset` files. Delay
  memory and temporary UI state are intentionally omitted.
- At the start of each block the processor copies the atomic parameters into a
  fixed array. Sample smoothing runs inside the generated kernel. Mono and
  stereo layouts require matching input and output channel counts.
