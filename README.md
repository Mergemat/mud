# MUD

Build an audio plugin from two files. `Sound.mud` processes the audio and publishes measurements. `View.mudx` draws a native editor and connects controls to host parameters. Hear it in a browser, measure it from the CLI and build VST3, AUv2 or standalone products.

[Website](https://mud.omarov.sh/) · [Manual](guide/) · [Plugins](https://github.com/Mergemat/low-fidelity) · [License](#license)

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

## Plugins

[Low Fidelity](https://github.com/Mergemat/low-fidelity) contains C60, just grain and Pitch Please, plus smaller examples of [spectral processing](https://github.com/Mergemat/low-fidelity/tree/main/Spectrum) and [live granulation](https://github.com/Mergemat/low-fidelity/tree/main/Grains). Each project includes its sound tests.

## Find one answer

Run `mud guide topics` to choose a chapter, `mud guide skill` for agent setup or ask for a topic directly.

```sh
mud guide knob
mud guide meter
mud guide spectral-quality
mud describe analyze peak
```

## Build from this checkout

With stable Rust and a C++17 compiler, test a processor from the project root. The launcher builds the CLI on first use.

```sh
./mud test tests/plugins/Drive.mud
```

Run `./mud build tests/plugins/Drive.mud` on macOS. The first build downloads verified JUCE, CMake and Ninja packages. See [portable builds](docs/PORTABLE.md) for Linux and Windows.

Edit manual topics in [guide](guide/). Run `cargo test --locked` for code changes.
See the [language spec](docs/SPEC.md),
[benchmark harness](docs/BENCH.md) and [site build](site/README.md).

## License

MUD and its examples use the [MIT License](LICENSE). You can sell plugins you make with MUD and keep your plugin source private. Include the MIT notice when distributing copies or substantial portions of MUD.

The native AU, VST3 and standalone wrappers use JUCE. Check [JUCE’s licensing options](https://juce.com/get-juce/) before distributing a plugin. See [dependencies and distribution](docs/THIRD-PARTY.md) for details.
