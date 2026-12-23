# MUD

MUD is a language for building mono and stereo audio effects. The author
defines the controls and writes the signal equations. An optional MUDX file controls layout, drawing and interaction.
The same source produces an offline processor, desktop plugins, a standalone
app and an offline Web Audio player. A [model](../skills/mud/references/language.md#model) declaration such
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
  `view "View.mudx";` selects a native editor. [Local imports](../skills/mud/references/views.md#imports)
  link named components, default components and named Canvas callbacks
  ahead of time. Imported files own their state, styles and relative paths. `view "relative.html";` explicitly selects a browser editor. See [C60](https://github.com/Mergemat/low-fidelity/blob/main/C60/Sound.mud) and its [native view](https://github.com/Mergemat/low-fidelity/blob/main/C60/View.mudx).
- A declaration or assignment ends in `;`. `//` starts a line comment.
  `Float`, `Hz`, `ms`, `dB` and `Bool` are distinct. `1s` means `1000ms`.
  Scaling by `Float` preserves a unit, dividing like units yields a ratio,
  and multiplying frequency by duration yields cycles. `gain` converts dB
  to linear amplitude. [Language reference](../skills/mud/references/language.md)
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
result has multiple consumers. See [stages](../skills/mud/references/spectral.md#stages).

A named `spectral tame 2048 { … }` declaration defines a callable
`Float -> Float` transform. Like a function, it can live in an include.
A call in `process` or a sample helper supplies one signal. Both channels
reach the transform together, so `otherMagnitude` describes the other
channel at this point in the chain. Each call owns the FFT, any local per-bin state and its filters or resynthesis buffers. A named transform may read plugin
parameters and call ordinary math helpers. Pass bin values explicitly
to those helpers. The optional `spread` has the same timing as below.

Serial latencies add. At a feed-forward join the compiler delays earlier
audio paths to the latest arrival. For example, mixing the input with a
1024-point mask at 48 kHz costs 512 samples, even at zero wet. Controls keep their
own timing. Musical delays and feedback are intentional effects and do
not contribute declared latency. The compiler does not solve timing loops
through storage. The engine allocates delay lines in prepare and clears
them on reset. It permits at most 16 named definitions, 16 expanded calls
and 1,048,576 frames of compensation per channel. Each call can have its own fixed or selectable FFT and overlap.
Oversampling applies to the whole signal path.

`mud inspect` reports the largest default host window in `fft_size` and a list of
calls in evaluation order in `spectral_stages`. Per-call delays there and
the final `latency_samples` are in host samples at 48 kHz. The latter includes any
resampling delay. A spectral symbol reports its own maximum host delay.

### Entry points

| Property | Sample mode | Spectral mode |
| --- | --- | --- |
| Declaration | `process { … }` | `spectral N { … }` or `spectral N spread { … }` |
| Execution | Each sample of each channel | Every scaled N/overlap host samples, each nonnegative bin of each channel |
| Input | `input` and opposite `other` | Complex coefficients, magnitudes and neighboring bins on both channels |
| State | Per channel | Per channel and bin |
| Output | One `Float` assigned to `output` | `bellGain`, `mask`, or paired `realOut` and `imagOut` |
| Reported latency | Zero at 1×, 64 samples at 2×, 72 at 4× | Zero for bells or half the largest scaled N for resynthesis, plus resampling delay |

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
A sample function can declare private buffers and buffer banks. Each
call site gets independent storage per channel, including nested calls
and unrolled iterations. A function cannot capture plugin buffers.
The 120-second limit includes all expanded delay lines, up to 2048 per channel.
`phasor` has independent phase at each call site. At plugin scope, `oversample 4;`
selects a fixed factor. `oversample quality offline 8;` selects a Choice
whose values are drawn from 1, 2, 4, 8, 16 and 32. The optional offline
override can be a declared factor or a second Choice parameter whose values
are a subset of the first. Resampling surrounds the entire graph.
`samplerate` gives the internal rate.

**Spectral programs.** `spectral [name] N [offline value] [overlap K
[offline value]] [spread]` accepts powers of two N from 64 to 8192 host
samples and K of 4 (default), 8 or 16. Either can be a Choice with the
same override rules as oversampling. A literal is fixed. Without an
override every render follows the live selection. With one, native
non-realtime processing, web Save WAV, `render --offline`, `render audition
--offline` and test cases with `"offline": true` substitute the override
for the live control without editing the preset. `offline_quality` maps
control IDs to constants or source IDs. Bounce substitution reads all
sources before writing any target.

The host multiplier H is 1 through 50 kHz, 2 above 50 kHz and 4 above
100 kHz. The graph uses the largest such multiplier that keeps all N × H × F
within 65536 points for every oversampling factor F. N × F alone must fit.
Analysis uses L = N × H × F points and a hop of L / K internal samples.
For x = π(i + ½)/L the window is sin(x)^1.25 × (1 + 0.14 cos(2x)),
scaled to a mean of ½. Synthesis tapers the newest 7/16 of that transform,
with the product of both windows normalized independently for each hop phase.
Each resynthesis stage reserves max(N) × H / 2 host frames. Resampling delay stays
fixed in host frames. A render reports the actual delay at its sample rate.
Spectral storage is
budgeted at 64 MiB per voice. Variable quality excludes delay buffers.
Each resynthesis stage pads shorter windows to its maximum delay. Prepared paths
carry per-bin state by frequency, prime for the reported latency and
crossfade for 5 ms. The latest pending selection wins during a transition.

**Live bell filters.** Assign `bellGain` (dB) once per bin, optionally with
`bellHz` (default `frequency`) and `bellQ` (Float, default 4). This output
excludes mask and complex assignments. The FFT analyses the stage input.
The audio runs through causal minimum-phase peaking filters with zero
added samples. The detector window is (x/π) × sin(x)^0.75 at the same normalization. Detector response depends on the window, scheduling and hop.
Quality switches warm up the new detector while the previous path plays.

A zero gain, a centre outside [1 Hz, internal Nyquist) or nonpositive Q
skips the candidate. Gains clamp to −48 through +12 dB and Q to 0.25–100.
Each channel retains up to 24 candidates by absolute gain. Centres
closer than half a bin compete for one slot. The first wins a tie.
Changes ramp over one hop. A retiring band fades to unity before reuse.
The `spectral_stages.output` field reports `bellGain`, `mask` or `complex`.

Interior bins use a one-sided peak scale of 2 / sum(window). DC and Nyquist
use 1 / sum(window). Fractional bin reads interpolate and clamp. Imaginary output
at DC and Nyquist is discarded. Mask and complex modes both reconstruct
conjugate bins. Parameters are sampled at the original frame boundary.
The engine schedules FFT and bin work across samples automatically for
stages whose maximum N is at least 2048. Explicit `spread` also splits smaller
stages with more than eight host samples per hop. Both use the same delay.
`fftSize` and `hopSamples` count internal samples. `peakBin` and `peakHz`
estimate a shared stereo peak. `phaseAdvance` and `phaseHz` measure per-channel
rotation between frames. A named spectral block owns its local state.
A helper reading bins, even through another helper, must run in a spectral
block. A helper with no bin dependency can also be used in `process`.
Grid constants and parameter-only coefficients can be computed outside
the bin loop. For stereo masks, `spectral_stages.linked_mask` describes
eligibility for shared computation. See [benchmarking](BENCH.md) and [spectral DSP](../skills/mud/references/spectral.md).

**Auxiliary inputs.** Sample processors reading `sidechain` or `otherSidechain`
declare a second input bus. Numbered reads such as `sidechain(3)` expose up to four key buses. An unconnected bus reads as zero. Use `stem name = signal;` for up to eight additional outputs. Extra keys and stems require fixed 1× processing. MIDI note
velocity and controller values are zero initially. `midiNote(60)` takes the
highest held velocity and `midiCC(1)` the latest value across channels.
Voice slots keep channel, key, sustain, bend, pressure and slide independent.
`sendNote` and `sendCC` enable a MIDI output bus. The manifest selects the host role independently.
See [Inputs](../skills/mud/references/language.md#inputs) and [Sample files](../skills/mud/references/language.md#sample-files).
The web preview uses zero for external inputs.

**Timing.** `beat` is a quarter note in milliseconds. `bpm` is a scalar.
`hasTempo` distinguishes supplied tempo from the 120 BPM fallback.
The native host supplies tempo, PPQ position, bar, meter, play and loop
state when available. `ppq` advances per frame while playing.
VST3 reconstructs continuous automation in normalized space and holds discrete values until their timestamp. AUv2 accepts immediate events and explicit ramps, up to 4,096 events per render. Offline automation splits a block at the requested frame. `render` keeps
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
only [public APIs](../skills/mud/references/html.md#libraries). An editor patch is validated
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
[Gesture regions](../skills/mud/references/views.md#headless-controls) bind parameters to input.
Canvas, meshes and shaders can share display values. Closing the editor
leaves processing and automation running. See [MUDX](../skills/mud/references/views.md)
and the [HTML bridge](../skills/mud/references/html.md) for renderer details.

## Tools and acceptance

One-shot commands default to concise text. `check` is silent on success.
`--json` selects structured output. `--fields` requests specific values,
`--save` writes a detailed artifact. Measurement summaries keep full precision in JSON.
`--full` expands the report. Only an explicit `--budget` caps stdout. `serve` supports newline JSON-RPC and
`lsp` supports editors.

The [JUCE wrapper](THIRD-PARTY.md) builds VST3 and standalone products on macOS, Windows and Linux. macOS also builds AUv2. The project’s [plugin kind](../skills/mud/references/language.md#instruments) selects the input bus layout. Its [version](../skills/mud/references/products.md#plugin-version) can change independently of the plugin code and parameter IDs. See [desktop builds](PORTABLE.md) for targets and validation.
