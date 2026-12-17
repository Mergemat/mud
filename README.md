# MUD

MUD is a toolkit for making audio plugins. Design a processor, build a custom editor, audition it in a browser, measure the result and package it for a DAW. A typed language, native compiler, audio lab, editor tools and agent interfaces all work on the same project. MUD builds VST3, AUv2, standalone apps and self-contained WebAssembly players. See [portable builds](docs/PORTABLE.md) for Linux and the Windows build path.

[Playground](https://mud-audio.vercel.app/) · [Docs](https://mud-audio.vercel.app/docs.html) · [Build from source](#build-from-this-checkout) · [License](#license)

## Start with one knob and a meter

[Sound](examples/Level.mud) declares a gain parameter, multiplies each sample by that gain and measures the output peak. [View](examples/level/View.mudx) connects the knob to the parameter and draws the measured level. [Two tests](examples/Level.test.json) check unity and +6 dB.

```sh
git clone https://github.com/Mergemat/mud.git
cd mud
./mud test examples/Level.mud
```

## Try the native editor loop

From a configured Mac checkout, run the following with a fresh capture directory.

```sh
./mud rehearse examples/Orbit.mud --build --capture out/take \
  --script examples/orbit/drag.json --duration 2 --movie out/Orbit.mov
```

The [rehearsal host](docs/NATIVE-VERIFY.md) loads the actual VST3, moves the XY control, checks both parameter values and writes PNGs, audio, a manifest and a movie. For authoring, try `mud guide canvas`, `mud guide shader` and `mud guide model`.

## Native editors

Describe the panel in [compiled MUDX and CSS](docs/NATIVE-SYNTAX.md). MUD checks bindings, expands components and packages a native scene. The processor owns sound and parameter state. An [analysis worker](docs/NATIVE-ANALYSIS.md) produces the plots. Native projects have no browser, JavaScript or React runtime in the plugin.

- [Unstyled controls](docs/CONTROLS.md) handle gestures and automation. Draw your own artwork or import [editable components](docs/COMPONENTS.md) from `"mud/ui"`. Add [images and meshes](docs/ASSETS.md) directly in MUDX.
- [Orbit](examples/orbit/View.mudx) combines spring physics, projected 3D particles and XY gestures in [one MUDX file](docs/CANVAS.md).
- [Prism](examples/prism/View.mudx) uses a single [WGSL shader](docs/WGSL.md) across Metal, WebGPU and Vulkan.
- [Neural](examples/Neural.mud) embeds a [trained recurrent network](docs/MODELS.md) in the audio kernel.
- [Silt](examples/Silt.mud) pairs a 4× saturator with a [custom control surface](examples/silt/View.mudx).
- [Strata](examples/Strata.mud) declares a spectrum, spectrogram, level and correlation. Its [view](examples/strata/View.mudx) contains no FFT code.
- [Halo](examples/Halo.mud) shows selectable oversampling, undo and redo, a DSP observation and [audio-reactive Metal](examples/halo/Glow.metal).

```sh
mud check examples/Silt.mud
mud build examples/Silt.mud
mud validate examples/Silt.mud --editor --capture out/native
```

The capture directory contains `vst3.png` and `au.png` from the actual packaged editors after a 6.25-second demo pass. The separate `mud web` and `mud snapshot` paths render the same scene in a browser with a fallback fill for Metal layers.

[Moving a Wave project to MUD](docs/MIGRATION.md)

```mud
plugin Trim "Wtrm" {
    param trim: dB = 0dB in -48dB..12dB smooth 10ms;
    process {
        output = input * gain(trim);
    }
}
```

For a plugin with a host quality menu, start with [Drive.mud](examples/Drive.mud). The entry file declares the live rates and bounce policy. The [saturator](examples/drive/Shape.mud) only describes the sound. Run `mud guide quality` or read [Oversampling](docs/OVERSAMPLING.md).

[Workshop](examples/Workshop.mud) combines a [DSP library](examples/workshop/Tools.mud),
two independent compressor instances and an unstyled [local panel](examples/workshop/Panel.js).
Use `mud guide libraries` for opt-in presets, A/B and undo, `mud guide functions`
for private DSP state or `mud guide inputs` for [MIDI and sidechain ducking](examples/Keyed.mud).

## Play it

[Open the playground](https://mud-audio.vercel.app/) · [Read the docs](https://mud-audio.vercel.app/docs.html)

Install on an Apple Silicon Mac with Apple's Command Line Tools and Python 3.9 or newer.

```sh
curl -fsSL https://mud-audio.vercel.app/install.sh | sh
```

The [website](site/README.md) includes live examples, their source files,
searchable docs and an installer. A local build opens directly from
`dist/site/index.html`. Start with Parallax, drag the ribbon and compare
the processed sound to bypass.

## Hear it

The [full Apple Silicon release workflow](docs/RELEASE.md) packages five examples and a listening page. The local website and CLI kit can be built separately. Open `Listen.html` in the full kit to hear the same performance dry, loudness matched and as a difference signal. Open a named player to load a file, adjust controls and save the result. Everything plays locally.

- [Contour](examples/Contour.mud) pipes a saturator through a spectral mask and compressor. Run `mud guide stages` for the call syntax and dry/wet timing.
- [LumenQuality](examples/LumenQuality.mud) exposes separate playback and bounce menus for oversampling, FFT size and overlap. Run `mud guide spectral-quality` and `mud test examples/LumenQuality.mud`.
- [Lumen](examples/Lumen.mud) reduces moving resonances with a stereo spectral processor. Its [WebGL editor](docs/LUMEN-UI.md) shows measured before and after spectra.
- [Parallax](examples/Parallax.mud) is a feedback delay with fractional reads and an [interactive shader](docs/PARALLAX-UI.md).
- [Trace](docs/TRACE.md) passes audio through unchanged. Inspect six seconds of stereo history, freeze a frame and read exact FFT bin levels.
- [Ember](examples/Ember.mud) runs a nonlinear processor at 4× the sample rate. [Pulse](examples/Pulse.mud) follows the host clock.

## First sound

With `mud` installed, start a project and give your agent a sound to aim for. The CLI contains the [reference](guide/index.md).

```sh
mud doctor
mud init Glow
cd Glow
mud check Sound.mud
mud test Sound.mud
mud audition Sound.mud
mud bench Sound.mud --block 128 --automate
```

`mud init` uses the current directory when you omit the path. It writes `Sound.mud`, `View.mudx`, `mud.toml`, a short `AGENTS.md`, the [authoring skill](guide/SKILL.md) at `.agents/skills/mud/SKILL.md` and a `.gitignore` for `out/` and `dist/`. Existing files are preserved. The processor name comes from the folder (`soft-clip` becomes `SoftClip`). Override it with `--name`. If one `.mud` file exists, MUD reuses it. With multiple files, select the entry with `--name Glow`.

To group plugins under your own name in Ableton Live, start with `mud init Glow --vendor "My Studio"`. For an existing project, create or edit `mud.toml` next to the entry `.mud` file.

```toml
vendor = "My Studio"
```

This sets the VST3 and AU creator for every entry in that directory. With no config, MUD uses `MUD`. Run `mud inspect Sound.mud --fields vendor` to check. After changing the name, rebuild, replace the installed plugins and rescan in your DAW. Keep the plugin code unchanged for session recall. See `mud guide vendor` for name limits.

Edit `Sound.mud` for processing and `View.mudx` for controls. Use `mud guide imports` for [local MUDX modules](docs/NATIVE-SYNTAX.md#imports). See [Prism](examples/prism/View.mudx) for a reusable [control](examples/prism/Control.mudx). `mud new Name.mud` still creates a single file with an automatic inspector. See `mud guide view` and `mud guide "signals UI"`.

A successful check is silent. Use `mud guide syntax` for a short reference, `mud COMMAND --help` for flags and `--json` for machine-readable results. `--fields` reads individual fields at full precision. `--save out/result.json` keeps every value in a file. `--budget 512` caps a terminal reply at 512 bytes. Reserve `--full` for redirecting large results.

## Build from this checkout

Use stable Rust, Xcode Command Line Tools and Python 3.9+ on Apple Silicon macOS. `./mud` builds the release CLI on first launch. The compiler, renderer and audio lab run independently of JUCE. Run `mud setup` once for native plugin builds with the installed CLI. For checkout builds, use the following commands.

```sh
python3 scripts/bootstrap.py
./mud build examples/Parallax.mud
./mud web examples/Parallax.mud --out dist/Parallax.html
```

Bootstrap fetches the pinned JUCE source and puts CMake and Ninja in a private virtual environment. Install `uv` or make Python 3.12 available for `--qa`. The web command fetches the pinned WASI SDK on first use. The private tools live in `.tools`, normally linked to `~/Library/Caches/mud-dev/toolchain`. `MUD_CACHE` overrides the native DSP cache. Generated files go in `out/` or `dist/`.

Open `dist/Parallax.html` in a modern browser and press play to audition the loop, or use a local audio file. The packaged Mac products are ad hoc signed for local use. Building leaves system plugin folders alone. The standalone app uses local audio devices. Turn monitoring down before enabling a live input.

## Where the code goes

- The [model](examples/parallax/Model.mud) sets stable parameter IDs, units, ranges, defaults and smoothing. Hosts store these IDs with your session.
- The [processor](examples/parallax/Processor.mud) runs per sample. You write the state equations, delay reads and feedback. `observe` declares a named signal you can render without editing the output.
- The [view](examples/parallax/View.html) is HTML, CSS and JavaScript. Use WebGL, Canvas or DOM controls. Bind changes through `window.MUD`. The [entry file](examples/Parallax.mud) connects the three. Omit the view for plain, automatic controls. Build and open trusted views only.
- Keep measurable expectations beside the entry point as [Name.test.json](examples/Parallax.test.json). Each case selects a generated source, parameters and inclusive metric bounds. `mud test` also checks reset, automation and block consistency at four rates.

## Listen, then measure

```sh
./mud generate demo --seconds 10 --out out/dry.wav
./mud render examples/Parallax.mud --input out/dry.wav --out out/wet.wav
./mud compare out/dry.wav out/wet.wav --match out/matched.wav --difference out/delta.wav
./mud spectrogram out/wet.wav --plot out/time.png --save out/time.json --fields summary.loudest.time_s
./mud render examples/Parallax.mud --signal impulse --seconds 3 --tap echo --out out/echo.wav
./mud response examples/Filter.mud --hz 1000 --fields hz,magnitude_db,phase_deg
./mud snapshot examples/Parallax.mud --set time=370 --out out/face.png
```

The level match writes a gain-adjusted copy of B. The difference file is raw B minus A. Read the [measurement conventions](docs/ANALYSIS.md) before interpreting a nonlinear effect's impulse response. The default audition phrase is synthesized from scratch by [demo.rs](src/demo.rs).

## Build tools and interfaces

- [Builds, verification and limitations](docs/RELEASE.md)
- [Performance and callback deadlines](docs/BENCH.md), [agent trials](docs/AGENTS.md) and [output costs](docs/CONTEXT.md)
- [Specification](docs/SPEC.md) and [implementation contracts](docs/CONTRACT.md)
- [Native host and bridge tests](host/README.md) and [editor capture](docs/UI-TESTS.md)
- [MCP tools and audio clips](docs/MCP.md), [VS Code and LSP](docs/EDITOR.md) and `./mud serve` for newline-delimited JSON-RPC
- [Independent DSP references](verification/numeric/README.md) and [native host parity](verification/host/README.md)
- [Ship CLI measurements](docs/SHIP.md)

The language builds mono/stereo audio effects. MIDI instruments, distribution signing and non-Mac native plugin packages are outside this release. JUCE is isolated in the [host adapter](host/). Review [third-party licensing](docs/THIRD-PARTY.md) before distributing any product.

## License

MUD and its examples use the [MIT License](LICENSE). You can sell plugins you make with MUD and keep your plugin source private. Include the MIT notice when distributing copies or substantial portions of MUD.

The native AU, VST3 and standalone wrappers use JUCE. Check [JUCE’s licensing options](https://juce.com/get-juce/) before distributing a plugin. See [dependencies and distribution](docs/THIRD-PARTY.md) for details.
