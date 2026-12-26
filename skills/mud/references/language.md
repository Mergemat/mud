# MUD Language Reference

## Lexical rules

- **Comments:** `//` to end of line. `/* */` is rejected (`BLOCK_COMMENT`).
- **Statement separators:** Newline-delimited; `;` is optional (handy for one-liners).
- **Identifiers:** ASCII `[A-Za-z_][A-Za-z0-9_]*`, case-sensitive.
- **Literals:** Decimal or scientific numbers with optional case-sensitive unit suffix:
  - bare number → `Float`
  - `Hz` → `Hz` · `kHz` → `Hz` (×1000)
  - `ms` → `ms` · `s` → `ms` (×1000)
  - `dB` → `dB`
  - `true` / `false` → `Bool`
- **Core syntax** `plugin`, `param` (`params {}`), `state` (`state {}`), `fn` (`@spectral fn`), `let`, `if`/`else` and `use` for relative file includes. Include each file only once. A repeated resolved path raises `INCLUDE_CYCLE`.

## Top-level declarations

These fragments show optional fields and assets. Use the [Drive example](../SKILL.md) for a standalone plugin.

```mud
plugin Name {
    code: "Ab12",                           // 4 alnum chars starting with A-Z (case-insensitive unique)
    tail: 4s,                               // optional host tail duration (ms/s)
    latency: 240,                           // optional explicit host latency override (samples)
    oversample: 4,                          // 1, 2, 4, 8, 16, 32 or a choice parameter
    offline_oversample: 8,                  // optional bounce override
    view: "View.mudx",                      // optional native .mudx editor
}

use "relative/path.mud"                     // splice declarations from another file (cycle-checked)

// Parameters (unit inferred from literals; display label defaults to Title Case of id)
param drive = 12dB in 0dB..30dB { smooth: 15ms, step: 0.1, label: "Drive", version: 1 }
param mode  = High { Eco: 1, Normal: 2, High: 4, Ultra: 8 }     // 2..64 options; smooth defaults to 0ms
params {
    cutoff = 2400Hz in 200Hz..12000Hz { log: true }       // continuous params default to smooth: 10ms
    mix    = 1      in 0..1
}

// Persistent memory (plugin-scope or local inside any fn)
state {
    y    = 0                                // scalar, shared across the pair in explicit stereo
    line = delay(1s)                        // read with .at(time) or .read(time), write with .push(x) or .write(x)
    osc  = phasor()                         // [0, 1) phase accumulator: osc.step(freq: Hz)
    net  = model("weights.json")            // neural network: net.run(x, ...)
}
```

**WAV convolution**

Declare `state ir = impulse("hall.wav")` and return `ir.run(x)` in `fn process(x)`. The compiler embeds the WAV. Each call site has independent history. Mono taps apply to both channels. Stereo taps apply to the corresponding channel. In `fn process(l, r)`, use `(ir.run(l), ir.run(r))`. Calls on the same handle alternate left and right in explicit stereo.

The first 128 taps run directly. The remaining taps use 128-sample partitions and 256-point FFTs. Convolution adds no scheduling latency. Delays in the recording itself remain audible. At a different processing rate MUD splits each tap between the two nearest sample times, preserving its weight. Use an IR at the target rate for exact sample reproduction. Changing the oversampling factor clears convolution history. Set the plugin's `tail` and use `--tail SEC` in renders to retain late reflections.

## Functions & entry points

- **Tail returns:** the last expression in a block is its return value (`return expr` also works).
- **Helper functions:** `fn lp(x, fc, ctx) { state y = 0; ... y }` — type annotations (`: Hz`, `-> Float`) are optional. Every call site expands inline with **private** `state`/`delay`/`phasor`/`model` slots. Recursion is forbidden (`RECURSION` at depth > 64).
- **Entry point `fn process(...)`:**
  - `fn process(x)` / `fn process(x, ctx)` → per-channel mono effect returning `Float`.
  - `fn process(l, r)` / `fn process(l, r, ctx)` → **explicit stereo effect** returning `(out_l, out_r)` in a single stereo pass.
  - `fn process(x, side, ctx)` or `fn process(l, r, side_l, side_r, ctx)` → sidechain inputs.
  - `fn process(midi, ctx)` / `fn process(ctx)` / `fn process()` → instrument or generator returning `Float` or `(l, r)`.
- **Spectral functions:**
  - `@spectral(fft: 2048, overlap: 4, offline_fft: 4096, offline_overlap: 8, spread: true) fn process(bin, ctx) { ... }` → top-level STFT plugin.
  - The largest live or offline window sets the stage latency. Enable `spread: true` to split a hop across callbacks when block size permits. This adds one quarter of that window to the reported latency. Smaller windows can already use the delay reserved for larger choices.
  - `@spectral(fft: 2048, overlap: 4) fn gate(bin, ctx) { ... }` → callable stage (`x |> gate` or `gate(x)`).
  - Repeated calls to one named stage share its storage. Bind a single result to reuse it. Declare separate stages for independent streams.
  - Return value selects output mode: `Float` (linear mask, unity gain at `1.0`), `bell(gain_db)` (gain clamped to `-48..+12 dB`), or `complex(re, im)`.

## Context objects

| Object | Fields / methods |
|---|---|
| `ctx` | `ctx.rate` (`Hz`), `ctx.bpm`, `ctx.beat` (`ms`), `ctx.has_tempo` (`Bool`), `ctx.ppq`, `ctx.channel` (`0\|1`). Sample-only: `ctx.other`, `ctx.side`, `ctx.other_side`. Spectral-only: `ctx.hop` (`ms`), `ctx.fft_size`, `ctx.hop_samples`. |
| `midi` | `midi.note(key)` (`[0, 1]`), `midi.cc(cc)` (`[0, 1]`), `midi.send_note(ch, k, v)`, `midi.send_cc(ch, cc, v)`. |
| `bin` | `bin.index`, `bin.freq` (`Hz`), `bin.mag`, `bin.other_mag`, `bin.real`, `bin.imag`, `bin.peak_index`, `bin.peak_freq` (`Hz`), `bin.mag_at(k)`, `bin.other_mag_at(k)`. |

The parser stores paths from the optional `scripts` header. Native editors use callbacks in the attached `.mudx` view.

Use `param bypass = false` directly in `if bypass { x } else { wet }`. CLI controls accept `true`, `false`, `1` and `0`. The native kernel treats host values at or above 0.5 as true. Bool switches change without smoothing.

### Sending MIDI

In sample DSP, `midi.send_note(2, 64, midi.note(60))` forwards the velocity of note 60 to note 64 on channel 2. `midi.send_cc(3, 11, midi.cc(1))` routes CC1 to CC11 on channel 3. Use channels 1..16 and numbers 0..127. The final argument accepts normalized 0..1 or a value above 1 on the 7-bit scale. Values are rounded and clamped to MIDI range.

Each call site tracks one note or controller. MUD evaluates sends on the first channel and first sub-sample of each host frame. A changed note, channel or velocity releases the previous note before starting the next one. Velocity zero releases it. A controller sends its initial value and subsequent changes. To repeat the same note, go through zero. For chords use separate call sites. Choose values with `if`, then send outside the branches.

See `midi_events` in `mud render --json` for sample offsets and message bytes. The kernel holds 2048 events per process call. Overflow increments DSP faults. A portable host should also inspect the adapter's `dropped` flag.

## Quality and latency

Use a number or a choice parameter for each quality setting. For example, replace `oversample: 4` with `oversample: mode` in the header above. FFT sizes are powers of two from 64 to 8192 and overlap is 4, 8 or 16. Defaults are 1× oversampling, FFT 2048 and overlap 4. Omitted offline settings follow playback.

MUD reserves 0, 64, 72, 76, 78 or 79 samples for a maximum oversampling factor of 1, 2, 4, 8, 16 or 32 respectively, including offline choices. It adds the reserved latency of each declared spectral stage. An explicit `latency` overrides the reported sample count. Check `mud show` before aligning renders.

## Types and unit algebra

Types: `Float` (dimensionless), `Hz`, `ms`, `dB`, `Bool`.

| Operation | Valid operands | Result | Scale |
|---|---|---|---|
| `+`, `-`, `%` | `(T, T)`, `(Float, T)`, `(T, Float)` (non-Bool) | `T` | `1` |
| `*` | `(Float, T)`, `(T, Float)` | `T` | `1` |
| `*` | `(Hz, ms)` or `(ms, Hz)` | `Float` (cycles) | `× 0.001` |
| `/` | `(T, T)` | `Float` | `1` |
| `/` | `(T, Float)` | `T` | `1` |
| `/` | `(Float, Hz)` / `(Float, ms)` | `ms` / `Hz` | `× 1000` |
| `== != < <= > >=` | matching units (or either `Float`) | `Bool` | — |
| `!`, `&&`, `\|\|` | `Bool` | `Bool` | — |
| `gain(x)` / `db(x)` | `dB\|Float` → `Float` / `Float` → `dB` | `Float` / `dB` | `exp(x * ln(10)/20)` / `20*log10(\|x\|) with a -300 dB floor` |

Precedence (tightest first): postfix `.field`/`.method()` → unary `- !` → `* / %` → `+ -` → `< <= > >= == !=` → `&&` → `\|\|` → `\|>`.

## Statements & branchless `if`

- `let x [: T] = expr` — mutable local binding; supports `=`, `+=`, `-=`, `*=`, `/=`.
- `tap("name", expr)` (or `expr |> tap("name")`) — records a named observation/meter tap and evaluates to `expr`.
- `if cond { a } else { b }` — branchless expression (`select`; supports `else if`, scalars, `(l, r)` tuples, `bell`, `complex`). Both arms evaluate; mutating `state`/delays/phasors inside a branch is refused (`BRANCH_EFFECT`).

## Neural models (`model`)

This model halves the input amplitude. Save it as `weights.json` beside the plugin.

```json
{"version":1,"inputs":1,"layers":[{"type":"linear","weight":[[0.5]],"bias":[0]}]}
```

```mud
plugin Half { code: "Half" }
state net = model("weights.json")
fn process(x) { net.run(x) }
```

With `mud analyze response Half.mud --hz 1000`, expect about −6.02 dB of gain.

Use version 1, 1..16 inputs and 1..16 layers. Each layer must accept the preceding width and the final output width must be 1.
- `{"type": "linear", "weight": [[...]], "bias": [...]}` (rows `1..64`)
- `{"type": "gru", "weight_ih": [[...]], "weight_hh": [[...]], "bias_ih": [...], "bias_hh": [...]}` (PyTorch gate order `r, z, n`, hidden `1..64`)
- `lstm` uses the same fields as `gru`, with four gates in PyTorch order `i, f, g, o` and hidden width `1..64`.
- `{"type": "tanh"}`, `{"type": "relu"}` or `{"type": "sigmoid"}`

Each `state net = model("...")` declaration owns independent recurrent hidden state (per call site when declared inside a helper `fn`).
