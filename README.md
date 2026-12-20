# MUD · Native audio plugins for coding agents

MUD is an open-source framework for building audio effects and instruments with an AI coding agent. Describe the sound, try it on your own recording, then load the plugin in your DAW as a VST3 or Audio Unit.

Your agent can write real-time DSP in `Sound.mud` and design a native editor with GPU shaders in `View.mudx`. MUD connects the controls to DAW automation and presets. Its CLI renders loudness-matched A/B clips, plots spectrograms and tests the compiled plugin against the original processor.

[Website](https://mud.omarov.sh/) · [Releases](https://github.com/Mergemat/mud/releases/latest) · [CI](https://github.com/Mergemat/mud/actions/workflows/mud.yml) · [Skill](guide/SKILL.md) · [Plugins](https://github.com/Mergemat/low-fidelity) · [License](#license)

## Use an agent

> Use https://mud.omarov.sh/ to build a stereo delay where each repeat loses a little more high end. Keep the first echo clear. Show me the spectrogram and let me hear it on my vocal.

[Agent setup](https://mud.omarov.sh/agent.md) covers installation and the [skill](guide/SKILL.md).

## Make a plugin

On Apple Silicon macOS with Apple’s Command Line Tools, run the [installer](site/install.sh).

```sh
curl -fsSL https://mud.omarov.sh/install.sh | sh
mud init Glow
cd Glow
mud audition Sound.mud
```

Check the installed build with `mud update --check`. Run `mud update` to refresh the CLI and manual.

## Plugins

[Low Fidelity](https://github.com/Mergemat/low-fidelity) contains C60, just grain and Pitch Please, plus smaller examples of [spectral processing](https://github.com/Mergemat/low-fidelity/tree/main/Spectrum) and [live granulation](https://github.com/Mergemat/low-fidelity/tree/main/Grains). Each project includes its sound tests.

## Find a capability

```sh
mud find stereo phase
mud spectrum --help
mud find spectrum coherence
```

## Build from this checkout

With stable Rust and a C++17 compiler, test a processor from the project root. The launcher builds the CLI on first use.

```sh
./mud test tests/plugins/Drive.mud
```

`mud build Sound.mud` produces a native VST3 and standalone app, plus an Audio Unit on macOS. Use `--universal` for both Mac architectures. Choose a [local target](docs/PORTABLE.md#local-targets) with `--target`. For optional [desktop CI](docs/PORTABLE.md#github-actions), `mud init --ci` adds a workflow and `mud ci build Sound.mud` collects the validated Mac, Windows and Linux packages from a pushed commit.

Edit manual topics in [guide](guide/). Run `cargo test --locked` for code changes.
See the [language spec](docs/SPEC.md),
[benchmark harness](docs/BENCH.md) and [site build](site/README.md).

## License

MUD and its examples use the [MIT License](LICENSE). You can sell plugins you make with MUD and keep your plugin source private. Include the MIT notice when distributing copies or substantial portions of MUD.

The native AU, VST3 and standalone wrappers use JUCE. Check [JUCE’s licensing options](https://juce.com/get-juce/) before distributing a plugin. See [dependencies and distribution](docs/THIRD-PARTY.md) for details.
