---
name: mud
description: Write, test, benchmark, and ship native audio plugins with MUD (the `mud` CLI). Write DSP in `.mud`, optional views in `.mudx`/WGSL, and suites in `.test.json`. Use for audio effects, MIDI instruments, generators, STFT spectral processors, neural models, WAV analysis/plotting, callback benchmarking, and JUCE VST3/AU/Standalone builds.
---

# MUD

Build VST3 plugins and standalone apps on Windows x64, Linux x64/arm64 and Apple Silicon. macOS also produces Audio Units. Run `mud bootstrap` once, then `mud build Sound.mud` and `mud validate Sound.mud`. Copy the entire VST3 bundle. Keep the Windows standalone EXE beside its DSP DLL.

- **Use only `mud`** for audio generation, processing, loudness/spectrum/spectrogram/harmonics/RT60 analysis, plotting, and testing — no external audio scripts or tools needed.
- **Stop on first failure:** `mud check` → `mud test` → `mud render audition` → `mud bench` → `mud build`. Exit codes: `0` ok, `1` compile/runtime/test fail, `2` CLI usage error (or zero `--case` matches).
- **Inner loop:** edit `Sound.mud`, run `mud check Sound.mud && mud test Sound.mud`. For audio QA, run `mud render audition Sound.mud --out out/ab` (use a fresh dir per take), listen to `dry.wav` vs `matched.wav`, and inspect `spectrum.png` + `spectrogram.png`.
- **Perf gate:** run `mud bench Sound.mud --rate 48000 --block 64 --automate` before finishing (budget is `1333.3 us`; aim for `0` misses and `0` faults).

## Write this

| Write | Not | Why |
|---|---|---|
| `plugin Name { code: "Ab12" }` (flat file) | `plugin Name "Ab12" { ... }` | Flat top-level layout, no outer wrapper block, semicolons optional |
| `param drive = 12dB in 0dB..30dB` | `param drive "Drive": dB = ... smooth 10ms;` | Unit inferred from literals, Title Case label & `10ms` smoothing automatic |
| `fn process(x)` / `fn process(l, r)` | `process { output = input; }` | Explicit audio I/O & tail-expression returns; `(l, r)` runs ONE stereo pass |
| `state line = delay(1s)` → `line.at(ms)` / `line.push(x)` | `buffer line = 1s;` / `read`/`write` | Unified `state` for scalars, delays, phasors, models, and impulses |
| `if cond { a } else { b }` | `if (cond) { state = x }` | Branchless expression (both arms evaluate; no state writes inside branches) |
| `ctx.rate`, `ctx.beat`, `midi.note(k)`, `bin.freq` | `samplerate`, `beat`, `midiNote(k)`, `frequency` | Explicit context objects (`ctx`, `midi`, `bin`), zero magic globals |
| `// comment` | `/* comment */` | Block comments are refused (`BLOCK_COMMENT`) |
| Unrolled helper `fn` calls | `for` / `while` loops | No runtime loops; every `fn` call site owns private `state`/`delay`/`phasor` |
| `{ smooth: 0ms }` on attack/release params | default 10ms smooth on filter/env coeffs | Unsmoothed params unlock block-level hoisting of `exp(-1 / (ctx.rate * attack))` |
| `let k = gain(drive); let inv = 1 / sqrt(k)` | calling `gain(drive)` twice or `/ sqrt(k)` in 4× loop | Hoisted automatically once per host frame; multiply `* inv` in inner path |
| `let wet = x \|> stage` (reuse `wet`) | calling `stage` twice | Each `stage` call allocates an independent FFT stream |
| Read all `line.at(ms)` taps BEFORE `line.push(x)` | `push` before `at` | `push` advances the circular write pointer |
| `--align` on oversampled/spectral renders | comparing unaligned wet vs dry | 4× oversample = 72 samples; 2048-pt STFT = 2048 samples latency |

## Everyday `.mud` language & built-ins card

6 keywords: `plugin`, `param` (`params {}`), `state` (`state {}`), `fn` (`@spectral fn`), `let`, `if`/`else` (+ `use`). Same as `mud guide lang` (`mud lang <name>` prints any single signature):

```text
Header:  plugin Name { code: "Ab12", tail: 4s, latency: 240, oversample: 4|qParam,
                       offline_oversample: 8|offParam, view: "View.mudx", scripts: ["mud:presets"] }
         use "rel.mud"                      // splice shared params/state/fns (newline-delimited; `;` optional)
Params:  param drive = 12dB in 0dB..30dB { smooth: 15ms, log: true, step: 0.1, label: "Drive" }
         param mode  = High { Eco: 1, Normal: 2, High: 4, Ultra: 8 }     // Choice (smooth: 0ms)
         param wide  = true                                               // Bool   (smooth: 0ms)
         params { ... }                     // group multiple params without repeating `param`
State:   state x = 0                        // f64 scalar (per-channel in sample, per-bin in @spectral)
         state line = delay(1s)             // line.at(ms) / line.read(ms), line.push(x)
         state osc  = phasor()              // osc.step(freq: Hz) -> [0, 1)
         state net  = model("weights.json") // net.run(x, ...)
         state ir   = impulse("hall.wav")   // ir.run(x)
         state { ... }                      // grouped; local `state` inside `fn` is private per call site
Entry:   fn process(x)              { ... }         // per-channel mono effect -> Float
         fn process(l, r)           { ... (ol, or) }// explicit stereo (1 pass!) -> (Float, Float)
         fn process(x, side, ctx)   { ... }         // sidechain (`side`, or `side_l, side_r`) + ctx
         fn process(midi, ctx)      { ... }         // MIDI synth -> Float or (Float, Float)
         @spectral(fft: 2048, overlap: 4) fn process(bin, ctx) { ... }  // top-level STFT
         @spectral(fft: 2048, overlap: 4) fn gate(bin, ctx) { ... }     // callable stage: `x |> gate`
Objects: ctx:  rate (Hz), bpm, beat (ms), has_tempo (Bool), ppq, channel (0|1)
               sample: other, side, other_side  |  spectral: hop (ms), fft_size, hop_samples
         midi: midi.note(key), midi.cc(cc), midi.send_note(ch, k, v), midi.send_cc(ch, cc, v)
         bin:  index, freq (Hz), mag, other_mag, real, imag, peak_index, peak_freq (Hz),
               bin.mag_at(k), bin.other_mag_at(k)
Units:   Float, Hz (kHz), ms (s), dB, Bool (inferred from literals; case-sensitive suffixes!)
         T±T->T | Float*T->T | T/Float->T | T/T->Float | Hz*ms->Float (x0.001) | Float/Hz->ms | Float/ms->Hz
         gain(dB|Float)->Float | db(Float)->dB | == != < <= > >= -> Bool | ! && || -> Bool
Math:    gain db select lerp clamp smoothstep min max abs sqrt sin cos tan tanh atan atan2
         exp log log2 log10 pow floor ceil round sign fract wrap   |   Constants: pi, tau, e
Inline:  tap("name", expr) or expr |> tap("name")   |   Spectral returns: Float (mask), bell(dB), complex(re, im)
         let x = ... (mutable; += -= *= /=)   |   if cond { a } else { b }   |   x |> f(a) == f(x, a)
```

## Idiomatic high-performance DSP recipes

All recipes compile cleanly, auto-hoist invariants, and run `< 2 us` per 64-frame stereo block (full runnable files + `.test.json` in `examples/`):

```mud
// 1-pole low-pass (private state per call site)
fn lp1(x, fc, ctx) {
    state y = 0
    let a = 1 - exp(-tau * (min(fc, ctx.rate * 0.45) / ctx.rate))
    y += a * (x - y)
    y
}

// 14 Hz DC blocker (alpha hoists once per block!)
state dc = 0
let dc_a = 1 - exp(-tau * (14Hz / ctx.rate))
dc += dc_a * (sig - dc)
let clean = sig - dc

// Stereo-linked feed-forward compressor (explicit stereo = ONE pass, detector runs once!)
fn follow(x, att, rel) {
    state env = 0
    let p = if x > env { att } else { rel }
    env = x + p * (env - x)
    env
}
fn process(l, r, ctx) {
    let att = exp(-1 / (ctx.rate * attack))              // attack/release have { smooth: 0ms } -> block-hoisted!
    let rel = exp(-1 / (ctx.rate * release))
    let env = max(abs(l), abs(r)) |> follow(att, rel)
    let over = max(0dB, db(max(env, 1e-6)) - threshold)
    let gr = tap("reduction", gain(-over * (1 - 1 / ratio)))
    (lerp(l, l * gr, mix), lerp(r, r * gr, mix))
}

// Modulated delay line (read all taps BEFORE push once; declare `tail: 8s` in plugin header)
state { line = delay(2s); lfo = phasor() }
let echo = line.at(clamp(time + drift * sin(tau * lfo.step(0.35Hz)), 1ms, 1990ms))
line.push(x + tanh(echo * feedback))

// Linked 2048-pt STFT stage (exact COLA unity at mask=1; hop-invariants hoist out of 2050-bin loop)
fn linked(bin, k) { max(bin.mag_at(k), bin.other_mag_at(k)) }
@spectral(fft: 2048, overlap: 4)
fn process(bin, ctx) {
    let thresh = gain(threshold)                         // hoisted once per hop
    let att = 1 - exp(-(ctx.hop / 6ms))                  // hoisted once per hop
    let rel = 1 - exp(-(ctx.hop / release))              // hoisted once per hop
    let lvl = max(linked(bin, bin.index), max(linked(bin, bin.index - 1), linked(bin, bin.index + 1)))
    let open = clamp((lvl - thresh * 0.5) / max(thresh * 0.5, 1e-6), 0, 1)
    lerp(1, lerp(gain(floor), 1, open), mix)
}
```

## Performance model (automatic compiler optimizations)

The MUD kernel compiler automatically performs:
1. **Constant folding** at compile time (`gain(-9dB)`, `tau * 14Hz` become `f64` literals).
2. **Fast `gain()`** via `exp(x * 0.11512925464970229)` (~4× faster than `pow(10, x/20)`).
3. **Block-invariant hoisting:** expressions of `ctx.rate` + `{ smooth: 0ms }` params run **once per callback block**.
4. **Frame-invariant hoisting:** expressions of smoothed params run **once per host frame** (not `2 * oversample` times).
5. **Single-pass explicit stereo:** `fn process(l, r)` emits one straight-line stereo body (no `for ch in 0..2` loop; shared detectors run once per frame).
6. **Hop-invariant hoisting:** `@spectral` expressions independent of `bin`/`state` run **once per STFT hop** (not `2 * bins` times).
7. **Precomputed spectral tables:** COLA sqrt-Hann windows & radix-2 FFT twiddles compute **once in `reset()`** (zero trig calls per hop).

## The CLI

`mud --help` / `mud <verb> -h` / `mud describe <verb>`. Global flags work before or after the verb: `--json`, `--format=tty|compact|json`, `--quiet`, `-V`.

| Goal | Command |
|---|---|
| Start & check | `mud init [DIR] [--kind effect\|instrument\|generator]` · `mud new FILE.mud` · `mud check FILE...` |
| Inspect & lookup | `mud explain FILE [--symbol NAME]` · `mud symbols FILE [--query Q]` · `mud lang [NAME]` · `mud guide [TOPIC\|list]` |
| Render & audition | `mud render FILE --out out/w.wav [--input WAV \| --signal S] [--set K=V] [--at SEC:TGT=V] [--tap OBS] [--align] [--offline]` · `mud render audition FILE --out out/ab` · `mud render generate SIGNAL --out out/s.wav` |
| Analyze & plot | `mud analyze WAV` · `mud analyze spectrum WAV [--hz F1,F2] [--plot PNG\|SVG]` · `mud analyze spectrogram WAV [--against B.wav] [--plot PNG]` · `mud analyze harmonics WAV [--freq HZ] [--plot PNG]` · `mud analyze response FILE.mud [--hz F1,F2] [--plot PNG\|SVG]` · `mud analyze decay WAV [--period-ms M] [--plot PNG]` · `mud analyze compare A.wav B.wav [--match WAV] [--difference WAV]` |
| Test & benchmark | `mud test FILE.mud [--suite JSON] [--case NAME]` · `mud bench FILE.mud [--rate 48000] [--block 64] [--iterations 5000] [--automate] [--matrix]` |
| Views & ship | `mud ui FILE.mud --out out/editor.json` · `mud doctor` · `mud bootstrap` · `mud build FILE.mud [--out dist] [-j 6]` · `mud portable FILE.mud --out out/port` · `mud validate FILE.mud --dist dist` |

**Signals:** `sine`, `impulse`, `demo`, `sweep`, `noise`, `stereo-noise`, `pink`, `two-tone`, `square`, `silence`.
**`--at` events:** `0.5:mix=0`, `1.0:@bpm=120`, `2.0:@bpm=off`, `0.1:@note60=110`, `0.4:@cc1=64`.
**`audition` outputs:** `dry.wav`, `wet.wav`, `matched.wav`, `diff.wav`, `spectrum.png`, `spectrogram.png` (orange=boost, blue=cut), `report.json`.

## Tests (`.test.json`) & views (`.mudx` / WGSL)

`mud test Sound.mud` runs 3 built-in invariants (reset determinism, block-31 vs block-128 invariance, 44.1/48/96 kHz stress) + auto-discovered `<Stem>.test.json`:

```json
[{
  "name": "mix returns to dry",
  "signal": "sine", "freq": 1000, "amp": 0.5, "rate": 48000, "seconds": 1.0,
  "set": ["threshold=-18", "mix=1"], "at": ["0.5:mix=0"], "align": true,
  "expect": {"faults": [0, 0]},
  "windows": [
    {"start": 0.2, "end": 0.45, "bands": [{"hz": [900, 1100], "gain_db": [-10, -5]}]},
    {"start": 0.7, "end": 0.95, "bands": [{"hz": [900, 1100], "gain_db": [-0.05, 0.05]}]}
  ]
}]
```

`expect` keys (`[min, max]`): `rms`, `rms_dbfs`, `peak`, `peak_dbfs`, `lufs`, `true_peak_dbtp`, `correlation`, `clipped_samples`, `latency_samples`, `faults`. `bands` keys: `hz: [lo, hi]`, `gain_db: [lo, hi]`, `outside_db: [lo, hi]`.

**Views & WGSL:** declare `view: "View.mudx"` in `plugin Name { ... }`. In `.wgsl`, implement `fn mud(uv: vec2f) -> vec4f`. Add named `Texture`, `Uniform`, `Buffer` and `Compute` children to a Shader layer to supply WGSL resources and schedule kernels. MUD injects `u: MUD` (`resolution`, `time`, `rate`, `paramCount`, `live`, `rms`, `peak`, `correlation`, `monoLoss`, `peakHz`, `params[256]`, `input[2049]`, `output[2049]`, `delta[2049]`, `custom[64]`) and uses the bundled Naga tool to compile the layer for Metal on macOS or Vulkan on Linux and Windows. Use `mud ui Sound.mud --out out/editor.json` to inspect both targets. Standalone WGSL modules with entry points use `mud shader file.wgsl --out out/file.metal` or `.spv`.

## Traps

| You see | Fix |
|---|---|
| `UNKNOWN_FN` (`lowpass`, `compressorGain`, `ln`, `mix`) | MUD compiles primitive math — write a 4-line `fn` helper, or use `log`/`lerp`/`gain`/`db` (`mud lang`) |
| `UNIT` on `f + t` or `param f = 100Hz in 20Hz..10ms` | Match units (`Hz`/`kHz`, `ms`/`s`, `dB`, `Float`, `Bool`); convert dB via `gain()`, divide like units for ratios |
| `BRANCH_EFFECT` inside `if`/`else` | DSP `if` is branchless (both arms evaluate); compute the value with `if`/`else` and assign `state` outside |
| `READONLY` assigning to a `param` | Bind a local `let x = drive` instead; params are host-controlled read-only inputs |
| `MODE` (`ctx.hop` in `process`, `delay` in `@spectral`) | Keep sample ops in `fn process` and bin ops in `@spectral fn`; compose via `x \|> stage` |
| `PLUGIN_CONFLICT` across two files | Bundle IDs fold case — choose distinct 4-char codes starting with `A-Z` |
| Wet/dry diff is huge on an oversampled or spectral plugin | Pass `--align` (`"align": true` in `.test.json`) to compensate reported latency |
| Spectral tone between bin centers loses level | Take a 3-bin lobe peak `max(linked(bin, bin.index), max(linked(bin, bin.index - 1), linked(bin, bin.index + 1)))` |
| `mud test --case X` exits `2` | Zero cases matched `X`; check the exact `"name"` string in `.test.json` |

## Where to read next

| Need | Read |
|---|---|
| One topic, offline | `mud guide overview\|lang\|cli\|test\|spectral\|ui\|perf\|errors\|traps` |
| Exact built-in signature | `mud lang [NAME]` |
| Exact CLI flags & JSON fields | `mud describe <verb>` or `mud <verb> -h` |
| Working, benchmarked plugins | `examples/` (`gain`, `saturator`, `compressor`, `delay`, `spectral_gate`, `synth`) |
| Full grammar, error codes, perf, UI | `references/{language,errors,cli,perf,ui}.md` |
