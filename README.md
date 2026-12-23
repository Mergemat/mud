# MUD · Audio DSP language & plugin toolkit

Write real-time audio DSP in 6-keyword `.mud` files and optional editors in `.mudx` / WGSL. MUD compiles `.mud` directly into zero-allocation native DSP kernels for instant offline rendering, verification, callback benchmarking, and native JUCE VST3/AU/Standalone plugins.

## Quick start

```sh
./mud guide                                            # 1-screen language & CLI overview
./mud check skills/mud/examples/compressor.mud         # lex, parse, unit-check & validate
./mud test skills/mud/examples/compressor.mud          # invariants + .test.json suite
./mud render audition skills/mud/examples/compressor.mud --out out/ab
./mud bench skills/mud/examples/compressor.mud --rate 48000 --block 64
./mud portable skills/mud/examples/compressor.mud --out out/portable
```

## Example (`compressor.mud`)

```mud
plugin Compressor { code: "Mcmp" }

params {
    threshold = -18dB in -48dB..0dB
    ratio     = 4     in 1..20
    attack    = 5ms   in 0.5ms..100ms { smooth: 0ms }
    release   = 80ms  in 10ms..500ms  { smooth: 0ms }
    mix       = 1     in 0..1         { smooth: 15ms }
}

fn follow(x, att, rel) {
    state env = 0
    let pole = if x > env { att } else { rel }
    env = x + pole * (env - x)
    env
}

fn process(l, r, ctx) {
    let att = exp(-1 / (ctx.rate * attack))
    let rel = exp(-1 / (ctx.rate * release))
    let slope = 1 - 1 / ratio

    let env = max(abs(l), abs(r)) |> follow(att, rel)
    let over_db = max(0dB, db(max(env, 1e-6)) - threshold)
    let gr = tap("reduction", gain(-over_db * slope))
    (lerp(l, l * gr, mix), lerp(r, r * gr, mix))
}
```

## Architecture

| Package | Responsibility |
|---|---|
| `pkg/mud_core` | Structured diagnostics with source carets/hints/fuzzy matching, `mud.toml`, WAV float/PCM I/O, radix-2 FFT, ITU-R BS.1770-4 LUFS & 4× true-peak, signal generators, MIDI SMF |
| `pkg/mud_compiler` | `.mud` lexer, parser, strict unit/builtin/mode checker with compile-time constant folding, optimizing native DSP kernel emitter (block/frame/hop hoisting, single-pass explicit stereo, precomputed COLA STFT & FFT tables, C ABI + `plugin.hpp`) |
| `pkg/mud_runtime` | Content-addressed kernel build cache (`cdylib` / `staticlib`), portable C `dlopen` bridge, sample-accurate block renderer, callback benchmarker |
| `pkg/mud_lab` | Welch spectrum, spectrogram, THD/THD+N harmonics, impulse response, Schroeder RT60 decay, stereo loudness-matched compare, `.test.json` & invariant test runner |
| `pkg/mud_plots` | Native RGBA8 PNG and SVG plot renderer with built-in bitmap font |
| `pkg/mud_view` | WGSL → WebGPU / Metal MSL 2.3 / SPIR-V 1.0 shader translator and `.mudx` HTML/TypeScript emitter |
| `pkg/mud_host` | Desktop JUCE CMake/Ninja builds, portable exports, JUCE/pluginval bootstrap, validation, web previews |
| `pkg/mud_lsp` | LSP (Content-Length JSON-RPC 2.0) and stdio RPC server |
| `app/mud` | Unified `mud` CLI with nested `render`/`analyze`, offline `guide`/`lang`/`describe`, JSON output, and shell completions |

## Docs & Agent Skill

- **Spec:** [docs/SPEC.md](docs/SPEC.md) · **Benchmarks:** [docs/BENCH.md](docs/BENCH.md) · **Desktop builds:** [docs/PORTABLE.md](docs/PORTABLE.md)
- **Agent skill:** [skills/mud/SKILL.md](skills/mud/SKILL.md) + `skills/mud/references/` + `skills/mud/examples/`

## License

MUD and its examples use the [MIT License](LICENSE). Native VST3/AU wrappers in `host/` use JUCE; check [JUCE’s licensing options](https://juce.com/get-juce/) before distributing plugins.
