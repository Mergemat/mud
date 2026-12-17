# Wave

Write a stereo audio effect as a small, typed sample program. Wave compiles it to a native kernel, renders audio, measures it and wraps the same code in a VST3, an AUv2, a standalone Mac app or a self-contained WebAssembly player.

```wave
plugin Trim "Wtrm" {
    param trim: dB = 0dB in -48dB..12dB smooth 10ms;
    process {
        output = input * gain(trim);
    }
}
```

For a plugin with a host quality menu, start with [Drive.wave](examples/Drive.wave). The entry file declares the live rates and bounce policy. The [saturator](examples/drive/Shape.wave) only describes the sound. Run `wave guide quality` or read [Oversampling](docs/OVERSAMPLING.md).

[Workshop](examples/Workshop.wave) combines a [DSP library](examples/workshop/Tools.wave),
two independent compressor instances and an unstyled [local panel](examples/workshop/Panel.js).
Use `wave guide libraries` for opt-in presets, A/B and undo, `wave guide functions`
for private DSP state or `wave guide inputs` for [MIDI and sidechain ducking](examples/Keyed.wave).

## Hear it

The [Apple Silicon release](docs/RELEASE.md) includes five effects and a listening page. Open `Listen.html` in the full kit to hear the same performance dry, loudness matched and as a difference signal. Open a named player to load a file, adjust controls and save the result. Everything plays locally.

- [Lumen](examples/Lumen.wave) reduces moving resonances with a stereo spectral processor. Its [WebGL editor](docs/LUMEN-UI.md) shows measured before and after spectra.
- [Parallax](examples/Parallax.wave) is a feedback delay with fractional reads and an [interactive shader](docs/PARALLAX-UI.md).
- [Trace](docs/TRACE.md) passes audio through unchanged. Inspect six seconds of stereo history, freeze a frame and read exact FFT bin levels.
- [Ember](examples/Ember.wave) runs a nonlinear processor at 4× the sample rate. [Pulse](examples/Pulse.wave) follows the host clock.

## First sound

With `wave` installed, start a project and give your agent a sound to aim for. The CLI contains the [reference](guide/index.md).

```sh
wave doctor
wave init Glow
cd Glow
wave check Glow.wave
wave test Glow.wave
wave audition Glow.wave
wave bench Glow.wave --block 128 --automate
```

`wave init` uses the current directory when you omit the path. It writes a bare gain processor, `wave.json`, a short `AGENTS.md`, the [authoring skill](guide/SKILL.md) at `.agents/skills/wave/SKILL.md` and a `.gitignore` for `out/` and `dist/`. Existing files are preserved. The processor name comes from the folder (`soft-clip` becomes `SoftClip`). Override it with `--name`. If one `.wave` file exists, Wave reuses it. With multiple files, select the entry with `--name Glow`.

To group plugins under your own name in Ableton Live, start with `wave init Glow --vendor "My Studio"`. For an existing project, create or edit `wave.json` next to the entry `.wave` file.

```json
{"vendor":"My Studio"}
```

This sets the VST3 and AU creator for every entry in that directory. With no config, Wave uses `Wave`. Run `wave inspect Glow.wave --fields vendor` to check. After changing the name, rebuild, replace the installed plugins and rescan in your DAW. Keep the plugin code unchanged for session recall. See `wave guide vendor` for name limits.

`wave new` creates individual files. Edit `Glow.wave` to change the sound. `wave new View.html` gives you a separate, unstyled view. Add `view "View.html";` inside the plugin to use it. `wave guide api` describes parameter gestures and full-rate stereo analysis.

A successful check is silent. Use `wave guide syntax` for a short reference, `wave COMMAND --help` for flags and `--json` for machine-readable results. `--fields` reads individual fields at full precision. `--save out/result.json` keeps every value in a file. `--budget 512` caps a terminal reply at 512 bytes. Reserve `--full` for redirecting large results.

## Build from this checkout

Use stable Rust, Xcode Command Line Tools and Python 3.9+ on Apple Silicon macOS. `./wave` builds the release CLI on first launch. The compiler, renderer and audio lab run independently of JUCE. Run `wave setup` once for native plugin builds with the installed CLI. For checkout builds, use the following commands.

```sh
python3 scripts/bootstrap.py
./wave build examples/Parallax.wave
./wave web examples/Parallax.wave --out dist/Parallax.html
```

Bootstrap fetches the pinned JUCE source and puts CMake and Ninja in a private virtual environment. Install `uv` or make Python 3.12 available for `--qa`. The web command fetches the pinned WASI SDK on first use. The private tools live in `.tools`, normally linked to `~/Library/Caches/wave-dev/toolchain`. `WAVE_CACHE` overrides the native DSP cache. Generated files go in `out/` or `dist/`.

Open `dist/Parallax.html` in a modern browser and press play to audition the loop, or use a local audio file. The packaged Mac products are ad hoc signed for local use. Building leaves system plugin folders alone. The standalone app uses local audio devices. Turn monitoring down before enabling a live input.

## Where the code goes

- The [model](examples/parallax/Model.wave) sets stable parameter IDs, units, ranges, defaults and smoothing. Hosts store these IDs with your session.
- The [processor](examples/parallax/Processor.wave) runs per sample. You write the state equations, delay reads and feedback. `observe` declares a named signal you can render without editing the output.
- The [view](examples/parallax/View.html) is HTML, CSS and JavaScript. Use WebGL, Canvas or DOM controls. Bind changes through `window.Wave`. The [entry file](examples/Parallax.wave) connects the three. Omit the view for plain, automatic controls. Build and open trusted views only.
- Keep measurable expectations beside the entry point as [Name.test.json](examples/Parallax.test.json). Each case selects a generated source, parameters and inclusive metric bounds. `wave test` also checks reset, automation and block consistency at four rates.

## Listen, then measure

```sh
./wave generate demo --seconds 10 --out out/dry.wav
./wave render examples/Parallax.wave --input out/dry.wav --out out/wet.wav
./wave compare out/dry.wav out/wet.wav --match out/matched.wav --difference out/delta.wav
./wave spectrogram out/wet.wav --plot out/time.png --save out/time.json --fields summary.loudest.time_s
./wave render examples/Parallax.wave --signal impulse --seconds 3 --tap echo --out out/echo.wav
./wave response examples/Filter.wave --hz 1000 --fields hz,magnitude_db,phase_deg
./wave snapshot examples/Parallax.wave --set time=370 --out out/face.png
```

The level match writes a gain-adjusted copy of B. The difference file is raw B minus A. Read the [measurement conventions](docs/ANALYSIS.md) before interpreting a nonlinear effect's impulse response. The default audition phrase is synthesized from scratch by [demo.rs](src/demo.rs).

## Build tools and interfaces

- [Builds, verification and limitations](docs/RELEASE.md)
- [Performance and callback deadlines](docs/BENCH.md), [agent trials](docs/AGENTS.md) and [output costs](docs/CONTEXT.md)
- [Specification](docs/SPEC.md) and [implementation contracts](docs/CONTRACT.md)
- [Native host and bridge tests](host/README.md) and [editor capture](docs/UI-TESTS.md)
- [MCP tools and audio clips](docs/MCP.md), [VS Code and LSP](docs/EDITOR.md) and `./wave serve` for newline-delimited JSON-RPC
- [Independent DSP references](verification/numeric/README.md) and [native host parity](verification/host/README.md)
- [Ship CLI measurements](docs/SHIP.md)

The language builds mono/stereo audio effects. MIDI instruments, distribution signing and non-Mac native plugin packages are outside this release. JUCE is isolated in the [host adapter](host/). Review [third-party licensing](docs/THIRD-PARTY.md) before distributing any product.
