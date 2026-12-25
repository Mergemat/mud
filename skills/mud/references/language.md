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
- **6 keywords:** `plugin`, `param` (`params {}`), `state` (`state {}`), `fn` (`@spectral fn`), `let`, `if`/`else` (plus `use` for file includes).

## Top-level structure (flat file)

```mud
plugin Name {
    code: "Ab12",                           // 4 alnum chars starting with A-Z (case-insensitive unique)
    tail: 4s,                               // optional host tail duration (ms/s)
    latency: 240,                           // optional explicit host latency override (samples)
    oversample: 4 | qualityParam,           // fixed 1|2|4|8|16|32 (pow2) or Choice param
    offline_oversample: 8 | bounceParam,    // optional bounce-time override
    view: "View.mudx",                      // optional native .mudx editor
    scripts: ["mud:presets"],               // optional editor scripts
}

use "relative/path.mud"                     // splice declarations from another file (cycle-checked)

// Parameters (unit inferred from literals; display label defaults to Title Case of id)
param drive = 12dB in 0dB..30dB { smooth: 15ms, log: true, step: 0.1, label: "Drive", version: 1 }
param mode  = High { Eco: 1, Normal: 2, High: 4, Ultra: 8 }     // 2..64 options; smooth defaults to 0ms
param wide  = true                                               // Bool (0..1); smooth defaults to 0ms
params {
    cutoff = 2400Hz in 200Hz..12000Hz       // continuous params default to smooth: 10ms
    mix    = 1      in 0..1
}

// Persistent memory (plugin-scope or local inside any fn)
state {
    y    = 0                                // f64 scalar (per-channel in sample, per-bin in @spectral)
    line = delay(1s)                        // circular delay line: line.at(ms) / line.read(ms), line.push(x)
    osc  = phasor()                         // [0, 1) phase accumulator: osc.step(freq: Hz)
    net  = model("weights.json")            // neural network: net.run(x, ...)
    ir   = impulse("hall.wav")              // stereo convolution IR: ir.run(x)
}
```

## Functions & entry points

- **Tail returns:** the last expression in a block is its return value (`return expr` also works).
- **Helper functions:** `fn lp(x, fc, ctx) { state y = 0; ... y }` — type annotations (`: Hz`, `-> Float`) are optional. Every call site expands inline with **private** `state`/`delay`/`phasor`/`model` slots. Recursion is forbidden (`RECURSION` at depth > 64).
- **Entry point `fn process(...)`:**
  - `fn process(x)` / `fn process(x, ctx)` → per-channel mono effect returning `Float`.
  - `fn process(l, r)` / `fn process(l, r, ctx)` → **explicit stereo effect** returning `(out_l, out_r)` (compiled as a single straight-line stereo pass!).
  - `fn process(x, side, ctx)` or `fn process(l, r, side_l, side_r, ctx)` → sidechain inputs.
  - `fn process(midi, ctx)` / `fn process(ctx)` / `fn process()` → instrument or generator returning `Float` or `(l, r)`.
- **Spectral functions:**
  - `@spectral(fft: 2048, overlap: 4, offline_fft: ..., offline_overlap: ..., spread: true) fn process(bin, ctx) { ... }` → top-level STFT plugin.
  - The largest live or offline window sets the stage latency. Enable `spread: true` to split a hop across callbacks when block size permits. This adds one quarter of that window to the reported latency. Smaller windows can already use the delay reserved for larger choices.
  - `@spectral(fft: 2048, overlap: 4) fn gate(bin, ctx) { ... }` → callable stage (`x |> gate` or `gate(x)`).
  - Return value selects output mode: `Float` (linear mask, exact COLA unity at `1.0`), `bell(gain_db)` (`-48..+12 dB` linear mask), or `complex(re, im)`.

## Context objects

| Object | Fields / methods |
|---|---|
| `ctx` | `ctx.rate` (`Hz`), `ctx.bpm`, `ctx.beat` (`ms`), `ctx.has_tempo` (`Bool`), `ctx.ppq`, `ctx.channel` (`0\|1`). Sample-only: `ctx.other`, `ctx.side`, `ctx.other_side`. Spectral-only: `ctx.hop` (`ms`), `ctx.fft_size`, `ctx.hop_samples`. |
| `midi` | `midi.note(key)` (`[0, 1]`), `midi.cc(cc)` (`[0, 1]`), `midi.send_note(ch, k, v)`, `midi.send_cc(ch, cc, v)`. |
| `bin` | `bin.index`, `bin.freq` (`Hz`), `bin.mag`, `bin.other_mag`, `bin.real`, `bin.imag`, `bin.peak_index`, `bin.peak_freq` (`Hz`), `bin.mag_at(k)`, `bin.other_mag_at(k)`. |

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
| `gain(x)` / `db(x)` | `dB\|Float` → `Float` / `Float` → `dB` | `Float` / `dB` | `exp(x * ln(10)/20)` / `20*log10(\|x\|)` |

Precedence (tightest first): postfix `.field`/`.method()` → unary `- !` → `* / %` → `+ -` → `< <= > >= == !=` → `&&` → `\|\|` → `\|>`.

## Statements & branchless `if`

- `let x [: T] = expr` — mutable local binding; supports `=`, `+=`, `-=`, `*=`, `/=`.
- `tap("name", expr)` (or `expr |> tap("name")`) — records a named observation/meter tap and evaluates to `expr`.
- `if cond { a } else { b }` — branchless expression (`select`; supports `else if`, scalars, `(l, r)` tuples, `bell`, `complex`). Both arms evaluate; mutating `state`/delays/phasors inside a branch is refused (`BRANCH_EFFECT`).

## Neural models (`model`)

JSON schema (`version: 1`, `inputs: 1..16`, `layers: 1..16`, final width `1`):
- `{"type": "linear", "weight": [[...]], "bias": [...]}` (rows `1..64`)
- `{"type": "gru", "weight_ih": [[...]], "weight_hh": [[...]], "bias_ih": [...], "bias_hh": [...]}` (PyTorch gate order `r, z, n`, hidden `1..64`)
- `{"type": "lstm", ...}` (PyTorch gate order `i, f, g, o`, hidden `1..64`)
- `{"type": "tanh" | "relu" | "sigmoid"}`
Each `state net = model("...")` declaration owns independent recurrent hidden state (per call site when declared inside a helper `fn`).
