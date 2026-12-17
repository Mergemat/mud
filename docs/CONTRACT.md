# What an author needs to know

For an audio effect, start with [the authoring guide](../guide/README.md).
This document is for changes to MUD itself.

Matt Pocock's [codebase design guide](https://www.aihero.dev/skills-codebase-design)
treats an interface as everything a caller must learn. That includes units,
operation order, failure modes and cost. His [dependency guide](https://github.com/mattpocock/skills/blob/main/skills/engineering/codebase-design/DEEPENING.md)
helps decide which boundaries need adapters and where to test them.

For MUD the useful question is whether removing a module would force
several callers to learn the same audio rule. If deleting the renderer
makes every CLI command learn how to flush latency and reset feedback,
that rule belongs in the renderer. If deleting a helper just removes a
second name for a calculation, keep the calculation near its caller.

## Boundaries

| Public decision | What MUD owns behind it | How to catch a disagreement |
| --- | --- | --- |
| Write a typed expression or query a symbol | [Compiler](../src/compiler/mod.rs) owns name resolution, units, location, dependencies, work limits and code generation | Fail a unit check in an include. Compare CLI and editor locations. |
| Combine sample and spectral calls | [Stage planner](../src/compiler/stages.rs) computes latency and inserts compensation. The [emitter](../src/compiler/emit/stages.rs) synchronizes channels. | Match separate kernels, verify impulse timing and compare generated code for pipes and calls. |
| Read `input`, `other`, `beat` or a bin | [Kernel emitter](../src/compiler/emit.rs) owns evaluation order, state, interpolation, ramps, reset and numerical recovery | Compare rendered samples at different block sizes and against an independent formula. |
| Render raw or aligned audio, a tap or a sustained probe | [One render pass](../src/audio.rs) starts clean, schedules events and compensates only the declared latency | A leading impulse moves by the reported latency. A musical echo retains its delay. |
| Measure loudness, dynamics or an exact time and frequency | [Lab](../src/lab/mod.rs) owns units, filter dependencies, calibration and grid selection | Compare a local query with a full report and an independent DFT. Include silence, clipped edges and gaps. |
| Bind a control and draw its face | [Controls](CONTROLS.md) own gestures, automation and accessibility. [Optional components](COMPONENTS.md) own artwork. | Compile the distributed and copied sources, compare scenes and exercise both hosts. |
| Draw GPU or 3D layers | [Shader passes](WGSL.md) and [asset layers](ASSETS.md) consume shared display values on the graphics side. | Check feedback, texture sampling, projection and pixels on native and preview targets. |
| Animate or handle input | [Canvas compiler](../src/view/behavior.rs) emits native and preview handlers. Each editor owns its simulation. | Replay an input script against the packaged VST3, assert parameters and compare frames. |
| Run learned DSP | [Models](MODELS.md) validate a local tensor graph and lower it to bounded kernel operations. | Match independent reference samples, channels and block boundaries. |
| Ship to another desktop | [Portable export](PORTABLE.md) bundles generated C++ and CMake inputs. | Load the compiled VST3 and reopen its editor on the destination. |
| Bind a parameter or internal DSP value | [Scene linker](../src/compiler/analysis.rs) resolves the native view against parameter and observation IDs. [Native editor](../host/NativeEditor.hpp) maps gestures onto the authoritative host controls. | Reject a missing ID, round-trip edits in AU and VST3, then close and reopen. |
| Show native live measurements | [Analysis engine](../host/NativeAnalysis.hpp) owns capture, latency alignment, FFT and history. The view requests presentation. | Compare known tones, silence and delayed input. Verify idle capture, queue overflow and recovery. |
| Ask for a browser parameter gesture, levels, samples or spectral bins | [Bridge](../ui/bridge.js) owns delivery, latency pairing, history, clock and FFT. The editor owns drawing and interaction. | Drag a control, automate it from the host, then send a high tone, a final transient and a stream reset. |
| Build or validate a product | [Product layer](../src/product.rs) owns bundle identity, generated files and invoking native or web adapters | Load both real plugin formats, recall state, exercise bypass and compare the web audio against the kernel. |

## What gets a command

Expose a command when an author can state a useful outcome and verify it
from outside the tool. `mud check` answers whether a program is valid.
`mud audition` prepares a level-matched decision with audio and plots.
`mud compare --bands` measures several ranges in one pass. `mud test
--replay` reconstructs one failed input. `mud validate` checks the thing
the author will deliver. Each can run without an editor or a conversation.

Use a flag or a field when the underlying operation is unchanged.
A new frequency, FFT size or time window is input to a measurement.
A plot, an exact value and a compact explanation are representations of
the same result. `mud describe COMMAND` should tell the caller which to
choose. A lookup must remain useful in the installed package with no
checkout.

Keep formula choices in the language. A tape delay can combine a buffer,
an oscillator, a nonlinear function and a filter chosen by the author.
A spectral editor can draw a custom curve or a ray-marched scene. Neither
requires MUD to define a preset sound or a visual theme.

A result lookup belongs with command help. `mud describe probe gain`
reads field examples generated from real output. It does no work on
audio and needs no project directory. Executing a probe still goes
through the same DSP and measurement code as the rest of MUD.
[The field audit](../verification/fields.py) compares actual projections
with full results through the public command line.

## Editor bridge

The view is an author-controlled document. It can draw a blank canvas,
build controls from plain DOM elements, render a shader or supply its own
graphics framework. MUD does not style the document. Omitting the view
provides plain controls. See [the API](../guide/views.md) and generate a
project-specific type declaration with `mud ui Name.mud --out MUD.d.ts`.

- Send gestures in parameter units. The bridge owns host normalization,
  automation notifications and delivery of restored values. The view
  chooses precision, gestures and drawing.
- For a calibrated overlay, subscribe to `MUD.onSpectrum`. It measures
  stereo power on latency-aligned audio. The 2,049 bins extend from DC
  through the host's Nyquist frequency. `delta` measures the change seen
  at the output. Only the DSP knows its internal control signal.
- For another transform or a phase display, use `MUD.onAudio`. Each
  channel has 4,096 samples at the host rate. Use the sample clock and
  discontinuity flags when maintaining history. The display can skip
  intervals, especially if JavaScript stalls. The small scope trace is
  suitable for drawing a waveform. Computing an FFT from it mislabels
  frequencies. For an exhaustive measurement, analyze a saved render.
- The view never owns audio scheduling or DSP state. Unsubscribe when a
  display is hidden. Test through `mud snapshot` with a real input,
  `mud validate Name.mud --editor` and a playable web export.

## What stays internal

- Code generation, native ABI, include layout, FFT scheduling, buffer
  offsets and resampling coefficients can change together. `emit` exists
  for inspection and integration. Generated headers are disposable.
- The browser document depends on the [view API](../guide/views.md).
  Packet formats, queue sizes, host thread callbacks and WebAssembly
  memory locations are private. New displays should use `onAudio` when
  they need different analysis from `onSpectrum`.
- Web Audio, AU and VST3 adapt a common processor. JUCE handles plugin
  lifecycle, state, host automation and native view embedding. The
  language, offline measurements and WebAssembly kernel do not require
  JUCE. The [host notes](../host/README.md) cover realtime limits.
- The CLI handles options, input paths and presentation. MCP handles
  workspaces, limits, tool schemas and short audio attachments. The
  language server handles buffers, positions and diagnostics. These
  adapters should request actual measurements or compiler answers.
  They must never copy a hop formula or simulate a processor.
- Use a new adapter boundary when there are genuinely different ways to
  supply or consume the same behavior. The [spectrogram](../src/lab/spectral.rs)
  reads either in-memory audio or bounded file windows. Both use one
  implementation of grid selection, stereo power, edge normalization and
  gap detection. This permits tiny point queries without a second FFT
  implementation.

## A change is ready when a caller can prove it

Exercise the public operation with an ordinary input, a boundary case and a
failure. For audio changes add an independent numerical or listening check.
For a real-time change record a distribution and deadline misses. For an
agent tool measure actual serialized bytes, including common errors, and
compare with the artifact on disk. Prefer an installed CLI in an empty
project for discovery tests. Reading the implementation to learn a required
step is evidence that the public guide or tool response is incomplete.
