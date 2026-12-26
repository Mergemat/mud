# MUD Language Specification

MUD is a statically unit-checked audio DSP language that compiles directly to zero-allocation native audio kernels (`cdylib` for offline rendering/testing/benchmarking, `staticlib` for native JUCE VST3/AU/Standalone builds).

## 1. Source files & lexical structure

- UTF-8 text, `.mud` extension, flat file layout (no outer wrapper block).
- **Comments:** `//` to end of line. `/* */` is refused (`BLOCK_COMMENT`).
- **Separators:** newline-delimited; `;` is optional.
- **Core syntax** `plugin`, `param` (`params {}`), `state` (`state {}`), `fn` (`@spectral fn`), `let`, `if`/`else` and `use` for relative file includes. Include each file only once. A repeated resolved path raises `INCLUDE_CYCLE`.
- **Identifiers:** `[A-Za-z_][A-Za-z0-9_]*`, case-sensitive.
- **Numeric literals:** decimal or scientific notation with optional case-sensitive unit suffix:

| Suffix | Type | Scale to canonical |
|---|---|---|
| *(none)* | `Float` | `1` |
| `Hz` / `kHz` | `Hz` | `1` / `1000` |
| `ms` / `s` | `ms` | `1` / `1000` |
| `dB` | `dB` | `1` |
| `true` / `false` | `Bool` | `1` / `0` |

## 2. Plugin header & includes

Every entry file starts with one flat `plugin` header:

```mud
plugin Name {
    code: "Ab12",                           // 4 ASCII alnum chars starting with A-Z (PLUGIN_CODE)
    tail: 4s,                               // host tail length (non-negative ms/s)
    latency: 240,                           // explicit host latency override (samples)
    oversample: 4,                          // 1, 2, 4, 8, 16, 32 or a choice parameter
    offline_oversample: 8,                  // optional bounce override
    view: "View.mudx",                      // native .mudx editor
}
```

- Bundle IDs fold case, so `mud check A.mud B.mud` rejects case-insensitive code collisions (`PLUGIN_CONFLICT`).
- `use "rel.mud"` splices top-level declarations (`param`, `state`, `fn`, `@spectral fn`) from a relative `.mud` file into the same plugin scope (cycle-checked: `INCLUDE_CYCLE`).

## 3. Parameters (`param` / `params {}`)

Units are inferred from literals; display labels default to Title Case of `id`; continuous parameters smooth at `10ms` by default (`0ms` for Choice and Bool):

```mud
param drive = 12dB in 0dB..30dB { smooth: 15ms, step: 0.1, label: "Drive", version: 1 }
param mode  = High { Eco: 1, Normal: 2, High: 4, Ultra: 8 }     // 2..64 options; value is Float
params {
    cutoff = 2400Hz in 200Hz..12000Hz { log: true }
    mix    = 1      in 0..1
}
```

Limits: at most 256 parameters (`LIMIT`). Duplicate names fail with `DUPLICATE`.

The parser stores paths from the optional `scripts` header. Native editors use callbacks in the attached `.mudx` view.

Use `param bypass = false` directly in `if bypass { x } else { wet }`. CLI controls accept `true`, `false`, `1` and `0`. The native kernel treats host values at or above 0.5 as true. Bool switches change without smoothing.

## 4. Unified persistent memory (`state` / `state {}`)

All cross-sample / cross-hop memory uses `state`, declared either at plugin scope or locally inside any `fn` (where every call site allocates private slots):

```mud
state {
    y    = 0                                // scalar per channel in process(x), shared in process(l, r)
    line = delay(1s)                        // circular delay line: line.at(ms) / .read(ms), line.push(x)
    osc  = phasor()                         // [0, 1) phase accumulator: osc.step(freq: Hz)
    net  = model("weights.json")            // linear/GRU/LSTM neural network: net.run(x, ...)
}
```

**WAV convolution**

Declare `state ir = impulse("hall.wav")` and return `ir.run(x)` in `fn process(x)`. The compiler embeds the WAV. Each call site has independent history. Mono taps apply to both channels. Stereo taps apply to the corresponding channel. In `fn process(l, r)`, use `(ir.run(l), ir.run(r))`. Calls on the same handle alternate left and right in explicit stereo.

The first 128 taps run directly. The remaining taps use 128-sample partitions and 256-point FFTs. Convolution adds no scheduling latency. Delays in the recording itself remain audible. At a different processing rate MUD splits each tap between the two nearest sample times, preserving its weight. Use an IR at the target rate for exact sample reproduction. Changing the oversampling factor clears convolution history. Set the plugin's `tail` and use `--tail SEC` in renders to retain late reflections.

## 5. Functions & explicit I/O (`fn` / `@spectral fn`)

- **Tail returns:** the final expression of any block is its return value (`return expr` also accepted). Parameter and return type annotations (`: Hz`, `-> Float`) are optional.
- **Call-site expansion:** user helper `fn`s expand inline with fresh private `state` slots per call site. Recursion is forbidden (`RECURSION` at depth > 64).
- **Entry point `fn process(...)`** (required: `ENTRY`):
  - `fn process(x)` / `fn process(x, ctx)` — per-channel effect returning `Float`.
  - `fn process(l, r)` / `fn process(l, r, ctx)` — **explicit stereo effect** returning `(out_l, out_r)` 2-tuple (single straight-line stereo pass, no channel loop).
  - `fn process(x, side, ctx)` or `fn process(l, r, side_l, side_r, ctx)` — external sidechain inputs.
  - `fn process(midi, ctx)` / `fn process(ctx)` / `fn process()` — MIDI instrument or generator returning `Float` or `(l, r)`.
- **Spectral functions (`@spectral`):**
  - `@spectral(fft: 2048, overlap: 4, offline_fft: 4096, offline_overlap: 8, spread: true) fn process(bin, ctx)` — top-level STFT plugin (`fft` in `64..8192` pow2 or Choice param, `overlap` in `4..16` pow2 or Choice param).
  - `@spectral(...) fn stage_name(bin, ctx)` — callable spectral stage invoked as `x |> stage_name` or `stage_name(x)`.
  - Repeated calls to one named stage share its storage. Bind a single result to reuse it. Declare separate stages for independent streams.
  - Return value selects resynthesis mode: `Float` (linear mask, unity gain at `1.0`), `bell(gain_db)` (gain clamped to `-48..+12 dB`), or `complex(re, im)`.

## 6. Context objects, locals, branchless `if`, and observations

- **`ctx`:** `ctx.rate: Hz`, `ctx.bpm: Float`, `ctx.beat: ms`, `ctx.has_tempo: Bool`, `ctx.ppq: Float`, `ctx.channel: Float` (`0|1`); sample-only `ctx.other`, `ctx.side`, `ctx.other_side`; spectral-only `ctx.hop: ms`, `ctx.fft_size`, `ctx.hop_samples`.
- **`midi`:** `midi.note(key)`, `midi.cc(cc)`, `midi.send_note(ch, k, v)`, `midi.send_cc(ch, cc, v)`.
- **`bin`:** `bin.index`, `bin.freq: Hz`, `bin.mag`, `bin.other_mag`, `bin.real`, `bin.imag`, `bin.peak_index`, `bin.peak_freq: Hz`, `bin.mag_at(k)`, `bin.other_mag_at(k)`.
- **`let`:** mutable local binding (`=`, `+=`, `-=`, `*=`, `/=`). Assigning to a `param` fails (`READONLY`).
- **`if cond { a } else { b }`:** branchless conditional expression (`else if` supported; handles scalars, `(l, r)` tuples, `bell`, and `complex`). Both arms evaluate; mutating `state`/delays/phasors inside a branch fails (`BRANCH_EFFECT`). Runtime `for`/`while`/`loop` are refused (`SYNTAX`).
- **`tap("name", expr)`** (or `expr |> tap("name")`): records observation `"name"` (queryable via `--tap`) and evaluates to `expr`.

### Sending MIDI

In sample DSP, `midi.send_note(2, 64, midi.note(60))` forwards the velocity of note 60 to note 64 on channel 2. `midi.send_cc(3, 11, midi.cc(1))` routes CC1 to CC11 on channel 3. Use channels 1..16 and numbers 0..127. The final argument accepts normalized 0..1 or a value above 1 on the 7-bit scale. Values are rounded and clamped to MIDI range.

Each call site tracks one note or controller. MUD evaluates sends on the first channel and first sub-sample of each host frame. A changed note, channel or velocity releases the previous note before starting the next one. Velocity zero releases it. A controller sends its initial value and subsequent changes. To repeat the same note, go through zero. For chords use separate call sites. Choose values with `if`, then send outside the branches.

See `midi_events` in `mud render --json` for sample offsets and message bytes. The kernel holds 2048 events per process call. Overflow increments DSP faults. A portable host should also inspect the adapter's `dropped` flag.

## 7. Types, unit algebra & built-ins

Types: `Float`, `Hz`, `ms`, `dB`, `Bool`.

| Operator | Valid operand types | Result type | Factor |
|---|---|---|---|
| Unary `-` / `!` | non-`Bool` `T` / `Bool` | `T` / `Bool` | `1` |
| `+`, `-`, `%` | `(T, T)`, `(Float, T)`, `(T, Float)` (non-`Bool`) | `T` | `1` |
| `*` | `(Float, T)`, `(T, Float)` | `T` | `1` |
| `*` | `(Hz, ms)` or `(ms, Hz)` | `Float` | `0.001` |
| `/` | `(T, T)` / `(T, Float)` | `Float` / `T` | `1` |
| `/` | `(Float, Hz)` / `(Float, ms)` | `ms` / `Hz` | `1000` |
| `== != < <= > >=` | matching `T` (or either `Float`) | `Bool` | — |
| `&&`, `\|\|` | `(Bool, Bool)` | `Bool` | — |
| `\|>` | `x \|> f(a)` desugars to `f(x, a)` | return of `f` | — |

Precedence (tightest first): postfix `.field`/`.method()` → `- !` → `* / %` → `+ -` → `< <= > >= == !=` → `&&` → `\|\|` → `\|>`.

**Math primitives (27):** `gain`, `db`, `select`, `lerp`, `clamp`, `smoothstep`, `min`, `max`, `abs`, `sqrt`, `sin`, `cos`, `tan`, `tanh`, `atan`, `atan2`, `exp`, `log`, `log2`, `log10`, `pow`, `floor`, `ceil`, `round`, `sign`, `fract`, `wrap` (constants `pi`, `tau`, `e`). Run `mud guide lang list` for all signatures or `mud guide lang gain` for a single function. Calling any undeclared function fails `UNKNOWN_FN` with a suggestion when a close match is available.

## 8. Execution model, latency & Kernel C ABI

- **Oversampling (`oversample`):** linear-phase polyphase halfband FIR cascades (`32`-tap primary + `8`-tap secondary). The maximum live or offline factor determines the reserved latency. The default report sums this with all declared stage latencies. An explicit `latency` overrides the report. Resampling latency in samples is `0` (1×), `64` (2×), `72` (4×), `76` (8×), `78` (16×), `79` (32×) host samples.
- **Spectral (`@spectral`):** overlap-add STFT using precomputed COLA sqrt-Hann analysis/synthesis windows (`ana * syn = Hann * (2 / overlap)`) and precomputed radix-2 twiddles for unity gain at mask `1.0`. The kernel packs both real channels into one complex transform. When both channels use the same real gain, the kernel can apply it to the packed spectrum directly. At 1× with a fixed window of at least 1024 samples and a fixed overlap, it starts the first FFT passes before the hop and finishes the last inverse passes as their outputs become due. Each stage reserves its largest live or offline window in host samples. Switching to a shorter window keeps that latency and uses the available delay to split the forward transform, bin processing and inverse transform across the hop.
- **Scheduling** with `spread: true` reserves an additional quarter of the maximum window so even the longest transform can be split. A 2048-point stage then reports 2560 samples of latency. The stage snapshots controls at the hop boundary. The scheduler works at eighth-hop intervals, pairing steps for four-sample hops. It writes the completed frame at three quarters of a hop so that a later quality change preserves that frame. The default keeps the original latency.
- **Bounce settings** accept fixed powers of two or independent Choice parameters for `offline_fft`, `offline_overlap` and `offline_oversample`. Omitted settings follow playback. Offline rendering leaves the live parameter values intact.
- **Fault protection:** non-finite outputs/states are clamped to `0.0` and increment the callback fault counter.
- **Kernel C ABI (`@export`, zero heap allocations):**

```c
uint64_t mud_kernel_state_len(double rate);
int32_t  mud_kernel_latency(double rate);
void     mud_kernel_reset(double* state, size_t state_len, double rate);
void     mud_kernel_set_tempo(double* state, size_t state_len, double bpm, int32_t valid);
void     mud_kernel_set_midi(double* state, size_t state_len, int32_t index, float value);
int32_t  mud_kernel_observations(const double* state, size_t state_len, float* out, size_t out_len);
uint64_t mud_kernel_process(
    double* state, size_t state_len,
    float* l, size_t l_len, float* r, size_t r_len,
    const float* params, size_t params_len,
    float* tap_l, size_t tap_l_len, float* tap_r, size_t tap_r_len, int32_t tap_index,
    const float* side_l, size_t side_l_len, const float* side_r, size_t side_r_len
);
```

## 9. Diagnostics

Use the error code and message first. Diagnostics include the stage, source location, caret and hint when available. Use `--format=compact` for short diagnostics or `--json` for structured output. See [errors.md](../skills/mud/references/errors.md) or run `mud guide errors`.
