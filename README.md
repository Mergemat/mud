# MUD

Build an audio plugin from two files. `Sound.mud` processes the audio and publishes measurements. `View.mudx` draws a native editor and connects controls to host parameters. Hear it in a browser, measure it from the CLI and build VST3, AUv2 or standalone products.

[Website](https://mud.omarov.sh/) · [Manual](guide/) · [Examples](examples) · [License](#license)

## Use an agent

Send your agent the [homepage](https://mud.omarov.sh/) and describe the sound.
[Agent setup](https://mud.omarov.sh/agent.md) covers installation and the [skill](guide/SKILL.md).

## Make a plugin

On Apple Silicon macOS with Apple’s Command Line Tools, run the [installer](site/install.sh).

```sh
curl -fsSL https://mud.omarov.sh/install.sh | sh
mud init Glow
cd Glow
mud audition Sound.mud
```

Check the installed build with `mud update --check`. Run `mud update` to refresh the CLI and manual. For 0.1.0, rerun the installer once.

## Examples

- [Silt](examples/Silt.mud) models a cassette deck with tape saturation, wear, wow, flutter and hiss. Switch the [native editor](examples/silt/View.mudx) to Spectrum to compare input and output.
- [Spectrum](examples/Spectrum.mud) compares each FFT bin with its neighbors and turns down narrow peaks around a chosen frequency.
- [Grains](examples/Grains.mud) plays four overlapping slices of the live input. Change the read speed to shift pitch and scatter the starting positions to vary the texture.

From the checkout, try a recording with `mud audition examples/Grains.mud --input take.wav`. Omit `--input take.wav` for the built-in demo. Listen to `clip.wav` in the output directory for a level-matched comparison.

## Find one answer

Run `mud guide topics` to choose a chapter, `mud guide skill` for agent setup or ask for a topic directly.

```sh
mud guide knob
mud guide meter
mud guide spectral-quality
mud describe analyze peak
```

## Build from this checkout

With stable Rust and a C++17 compiler, run the first example from the project root. The launcher builds the CLI on first use.

```sh
./mud test examples/Silt.mud
```

Run `./mud build examples/Silt.mud` on macOS. The first build downloads verified JUCE, CMake and Ninja packages. See [portable builds](docs/PORTABLE.md) for Linux and Windows.

Edit manual topics in [guide](guide/). Run `cargo test --locked` for code changes.
See the [language spec](docs/SPEC.md),
[benchmark harness](docs/BENCH.md) and [site build](site/README.md).

## License

MUD and its examples use the [MIT License](LICENSE). You can sell plugins you make with MUD and keep your plugin source private. Include the MIT notice when distributing copies or substantial portions of MUD.

The native AU, VST3 and standalone wrappers use JUCE. Check [JUCE’s licensing options](https://juce.com/get-juce/) before distributing a plugin. See [dependencies and distribution](docs/THIRD-PARTY.md) for details.
