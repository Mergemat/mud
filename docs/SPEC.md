# MUD 0.1

MUD is a language for building mono and stereo audio effects. The author
defines the controls and writes the signal equations. An optional MUDX file controls layout, drawing and interaction.
The same source produces an offline processor, desktop plugins, a standalone
app and an offline Web Audio player. A [model](MODELS.md) declaration such
as `model tone "weights.json";` binds a local trained network to a callable
function in `process`. Float inputs follow training order. The compiler
validates shapes and budgets and allocates independent state per expanded
call site and channel.

## A complete effect

```mud
plugin Glide "Wgld" {
    param time: ms = 240ms in 1ms..900ms smooth 20ms;
    param feedback: Float = 0.4 in 0..0.95;
    param mix: Float = 0.3 in 0..1;
    state tone = 0;
    buffer tape = 1s;
    tail 10s;
    fn blend(a: Float, b: Float, w: Float) -> Float {
        return a + (b - a) * w;
    }
    process {
        let echo = read(tape, time);
        tone = tone + 0.4 * (echo - tone);
        write(tape, input + tanh(tone * feedback));
        observe wet = tone;
        output = blend(input, tone, mix);
    }
}
```

With the default controls, an impulse produces a direct signal followed
by a filtered repeat 240 ms later. `mud render Glide.mud --signal impulse
--tap wet --out wet.wav` isolates the repeat. A tap only measures a value
the author explicitly names.

## Source and types

- A `.mud` entry contains one `plugin` with an ASCII identifier, a quoted
  four-character alphanumeric ID starting with an uppercase letter and a
  block of declarations. Keep the plugin ID and parameter identifiers stable
  for existing projects. `mud new` writes a fresh code into the source once.
  Pass `--code Ab23` for a specific ID. Each default draw has 26 × 36³
  possibilities after folding case. This reduces collisions between authors
  who use the same name but cannot guarantee uniqueness. Check all entry
  points together with `mud check A.mud B.mud`. A conflict points to the
  second code. The check folds case because
  [Apple bundle IDs are case-insensitive](https://developer.apple.com/documentation/BundleResources/Information-Property-List/CFBundleIdentifier).
  The same four characters also feed the AU subtype and VST3 class ID.
  Choose distinct names for bundles sharing an output folder.
- `include "relative.mud";` inside the plugin brings in declarations.
  `view "View.mudx";` selects a native editor. [Local imports](NATIVE-SYNTAX.md#imports)
  link named components, default components and named Canvas callbacks
  ahead of time. Imported files own their state, styles and relative paths. `view "relative.html";` explicitly selects a browser editor. See the
  [split effect](../examples/Parallax.mud) and its [source files](../examples/parallax/).
- A declaration or assignment ends in `;`. `//` starts a line comment.
  `Float`, `Hz`, `ms`, `dB` and `Bool` are distinct. `1s` means `1000ms`.
  Scaling by `Float` preserves a unit, dividing like units yields a ratio,
  and multiplying frequency by duration yields cycles. `gain` converts dB
  to linear amplitude. [Language reference](../guide/language.md)
- A numeric `param` has a default and range. A `let` binding is immutable.
  A `state` assignment takes effect immediately. User functions have typed
  arguments and one return type. Each call site has private local `state`, independent across nested calls, channels and spectral bins. Both
  branches of `select` run, so bound a denominator or log input before use.
- The Rust frontend checks names, units, dependency cycles, bounds and
  processing mode. An error identifies a source file, a one-based position
  and a diagnostic code. Compilation emits a C++ kernel from checked
  operations. Build metadata includes source locations and control ranges.

## Processing contract

An effect has one entry point. Use `process` to compose sample and spectral
work. An unnamed `spectral N` is a complete effect with one transform.

### Composition

`x |> f(a) |> g` parses as `g(f(x, a))`. The pipe is left associative with
lower precedence than all arithmetic, comparisons and logical operators.
Both spellings compile to identical calls. Use a local binding when a
result has multiple consumers. See [Contour](../examples/Contour.mud).

A named `spectral tame 2048 { … }` declaration defines a callable
`Float -> Float` transform. Like a function, it can live in an include.
A call in `process` or a sample helper supplies one signal. Both channels
reach the transform together, so `otherMagnitude` describes the other
channel at this point in the chain. Each call owns the FFT, overlap,
inverse and any local per-bin state. A named transform may read plugin
parameters and call ordinary math helpers. Pass bin values explicitly
to those helpers. The optional `spread` has the same timing as below.

Serial latencies add. At a feed-forward join the compiler delays earlier
audio paths to the latest arrival. For example, mixing the input with a
1024-point stage costs 1024 samples, even at zero wet. Controls keep their
own timing. Musical delays and feedback are intentional effects and do
not contribute declared latency. The compiler does not solve timing loops
through storage. The engine allocates delay lines in prepare and clears
them on reset. It permits at most 16 named definitions, 16 expanded calls
and 1,048,576 frames of compensation per channel. Each call can have its own fixed or selectable FFT and overlap.
Oversampling applies to the whole signal path.

`mud inspect` reports the largest default host window in `fft_size` and a list of
calls in evaluation order in `spectral_stages`. Per-call delays there and
the final `latency_samples` are in host samples. The latter includes any
resampling delay. A spectral symbol reports its own maximum host delay.

### Entry points

| Property | Sample mode | Spectral mode |
| --- | --- | --- |
| Declaration | `process { … }` | `spectral N { … }` or `spectral N spread { … }` |
| Execution | Each sample of each channel | Every N/overlap host samples, each nonnegative bin of each channel |
| Input | `input` and opposite `other` | Complex coefficients, magnitudes and neighboring bins on both channels |
| State | Per channel | Per channel and bin |
| Output | One `Float` assigned to `output` | A real `mask` or a `realOut` and `imagOut` pair |
| Reported latency | Zero at 1×, 64 samples at 2×, 72 at 4× | Largest N plus `8 × max(1, N/256)` with `spread`, plus rate filter delay |

Both channels read the original input. In mono, the opposite input is the
same signal. Parameters start at the requested value. A smoothed change
ramps linearly for the declared duration. Reset restores initial state,
delay memory, oscillator phase and transform history. `tail` declares an
expected decay time to the host. It does not truncate feedback.

**Named choices.** `param quality "Quality": Choice = High { Eco=1, High=4 };`
declares a discrete host parameter. Use 2–64 unique identifiers in order
of strictly increasing finite values. The default names an option. Choices
have no smoothing and evaluate to the selected number (`Float`) in DSP.
The host automates option positions. MUD stores values under stable
parameter IDs. Keep option order and values stable after release.

**Sample programs.** Read a declared buffer at any fractional age from
one sample through its duration. The reader clamps the age and interpolates
linearly. Advance each buffer with one `write` per processing step.
`phasor` has independent phase at each call site. At plugin scope, `oversample 4;`
selects a fixed factor. `oversample quality offline 8;` selects a Choice
whose values are drawn from 1, 2, 4, 8, 16 and 32. The optional offline
override can be a declared factor or a second Choice parameter whose values
are a subset of the first. Resampling surrounds the entire graph.
`samplerate` gives the internal rate. See [filter response and cost](OVERSAMPLING.md).

**Spectral programs.** `spectral [name] N [offline value] [overlap K
[offline value]] [spread]` accepts powers of two N from 128 to 8192 host
samples and K of 4 (default), 8 or 16. Either can be a Choice with the
same override rules as oversampling. A literal is fixed. Without an
override every render follows the live selection. With one, native
non-realtime processing, web Save WAV, `render --offline`, `audition
--offline` and test cases with `"offline": true` substitute the override
for the live control without editing the preset. `offline_quality` maps
control IDs to constants or source IDs. Bounce substitution reads all
sources before writing any target.

At factor F the Hann analysis and synthesis use N × F points and hop by
N × F / K internal samples. This preserves frequency spacing and hop time.
The compiler checks every possible setting. N × F may be at most 65536.
Spread requires more than eight host samples per hop. Spectral storage is
budgeted at 64 MiB per voice. Variable quality excludes delay buffers.
Each stage pads shorter windows to its maximum delay. Prepared paths
carry per-bin state by frequency, prime for the reported latency and
crossfade for 5 ms. The latest pending selection wins during a transition.

A bin-centered unit sine has
magnitude 1. Fractional bin reads interpolate and clamp. Imaginary output
at DC and Nyquist is discarded. Mask and complex modes both reconstruct
conjugate bins. Parameters are sampled at the original frame boundary.
`spread` distributes the work across nine positions in the audio stream.
It trades fixed latency for lower burst cost. See the [language examples](../guide/spectral.md)
and [measured scheduling limits](SPECTRAL.md).

**Auxiliary inputs.** Sample processors reading `sidechain` or `otherSidechain`
declare a second input bus. An unconnected bus reads as zero. MIDI note
velocity and controller values are zero initially, with a shared value per
number across channels. `midiNote(60)` and `midiCC(1)` enable a MIDI effect
(AU type `aumf`) and use host event positions. See [Inputs](../guide/language.md#inputs).
These are effect inputs. The web preview uses zero for external inputs.

**Timing.** `beat` is a quarter note in milliseconds. `bpm` is a scalar.
`hasTempo` distinguishes supplied tempo from the 120 BPM fallback.
The native host publishes controls and tempo at block boundaries.
Offline automation splits a block at the requested frame. `render` keeps
processing latency by default. `--align` appends silence and removes the
leading latency. Auditions and comparison probes align automatically.
An intentional musical delay remains audible after alignment.

**Limits.** The compiler rejects more than 256 parameters, 128 taps,
64 states per spectral bin, 120 seconds of combined delay storage per
channel after multiplying by the oversampling factor, 64 nested calls or
65,536 expanded instructions per host sample. These bounds limit generated
work. The instruction estimate includes bins per hop and both active
paths during a quality transition. They cannot guarantee a deadline on a particular machine. No
processor syntax performs unbounded iteration, recursion, I/O, allocation
or locking. Reported numerical recoveries are faults worth investigating.
A finite signal can still clip, oscillate or be uncomfortably loud.

## Library boundary

An `include` shares DSP declarations. A typed helper can allocate private
state with a literal initializer inside its body. Nested calls expand after
checking work and recursion, up to 2048 cells in sample mode or 64 per
spectral bin. Reset, sample-rate changes and channel separation follow
the same rules as top-level state. A single `let` shares the result.

`script` bundles up to 64 distinct local JavaScript files or named optional
libraries in declaration order. Code runs after the bridge and before the
document. Keep the entire editor below 8 MiB. The optional libraries use
only [public APIs](../guide/views.md#libraries). An editor patch is validated
before publishing. A concurrent audio block can keep the previous complete
values. The DAW receives normal individual parameter gestures. Host
automation does not populate the editor undo stack. The inactive side of
an A/B pair can live in the instance's 64 KiB JSON session. Active audio
always comes from parameters. Restoring a session never executes JS on
the audio thread.

## Editor and measurement contract

The default editor uses the same native scene machinery as an authored
`.mudx` file. Native projects reject `script` declarations. Components, layout,
local CSS and parameter references are resolved at build time. A compiled
scene contains geometry, drawing primitives, control IDs, optional compiled canvas handlers and shader
layers and measurement requests. The native host renders it with JUCE
and binds gestures to the processor's actual parameters. Each instance owns
its state, including optional A/B slots and bounded edit history.

`analysis { before = spectrum(input); after = spectrum(output); }` declares
named, read-only measurements. Use `source={analysis.before}` in MUDX.
Unused declarations do no work. The engine shares aligned stereo capture,
FFT and history across visible layers. A separate signal class,
`value(name)`, reads an existing `observe name = ...;` in process. It
publishes the latest left-channel value at block rate from the active
quality path. It is a scalar snapshot, independent of the latency-aligned
history. Do every calculation that affects sound inside the processor.
[Controls](CONTROLS.md) bind gestures to parameters and actions without
requiring any resting artwork. [Components](COMPONENTS.md) in `mud/ui`
expand into the same primitives as local imports. [Canvas](CANVAS.md)
maps engine measurements to drawing commands and animation state. Its
64 shared display values can drive [meshes](ASSETS.md) and [GPU passes](WGSL.md).
Display values never feed DSP. Native processing continues with no editor.
See [view syntax](NATIVE-SYNTAX.md), [analysis](NATIVE-ANALYSIS.md) and
[canvas handlers](CANVAS.md). [WGSL](WGSL.md) targets Metal, WebGPU and optional Vulkan.
[Metal-only shaders](NATIVE-SHADER.md) use their declared fallback on the web.

### Explicit HTML views

An HTML view or a script-only project uses the browser host. Authors control
the entire document, including CSS, SVG, Canvas, WebGL and GLSL.
`MUD.params` provides control metadata. Bind gestures and host changes
through the [view API](../guide/views.md). `MUD.drag(element, id)` is
optional behavior for a custom slider or dial. It has no visual theme.
Use `begin`, `set` and `end` directly for other input models.
Audio runs independently of the
document. Closing it must leave the processor and automation intact.

`MUD.subscribe` includes output peaks and a short display trace. For a
frequency plot, use `MUD.onSpectrum` for 2,049 bins up to the actual
Nyquist frequency or `MUD.onAudio` for 4,096 full-rate samples of
latency-aligned input and output on each channel. Delivery can overlap
or skip. Check `validFrames`, `advanceFrames` and `discontinuity` before
accumulating history. Output minus input is an observed level change.
It cannot identify an internal detector's gain. For exact measurements
across a whole file use the [offline lab](ANALYSIS.md).

## Tools and acceptance

One-shot commands default to concise text. `check` is silent on success.
`--json` selects structured output. `--fields` requests specific values,
`--save` writes a detailed artifact. `--full` removes the default limit. An
explicit `--budget` always caps the terminal response. `serve` supports newline JSON-RPC, `mcp` exposes tools and
`lsp` supports editors. Read the [interface decisions](CONTRACT.md) before
adding a command or a second implementation of a measurement.

A release should pass source, diagnostic and kernel tests, agree with
independent numerical references, verify real plugin state and bypass,
exercise automation with the editor open, verify the offline player's
audio against native output, and measure callback tails and output cost.
Use separate author projects with an installed CLI and the public guide
for usability trials. Reproduction starts in [the project guide](../README.md).

This release targets local Apple Silicon macOS use. The native wrapper
uses [JUCE](THIRD-PARTY.md). Distribution signing, notarization, MIDI
instrument support, multichannel buses and native packages for other
platforms are outside this release.
