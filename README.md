# MUD · Native audio plugins for coding agents

MUD is an open-source language and toolkit for building native audio effects and instruments with coding agents. Write real-time DSP in `Sound.mud` and build the editor in `View.mudx` with interactive controls, Canvas and GPU shaders. Declare a parameter once and use it in the processor, editor, DAW automation and presets.

The CLI lets an agent test the plugin as it builds. It can measure an impulse response, compare loudness-matched renders, check how automation changes the sound and open the compiled plugin in a test host.

[Website](https://mud.omarov.sh/) · [Releases](https://github.com/Mergemat/mud/releases/latest) · [CI](https://github.com/Mergemat/mud/actions/workflows/mud.yml) · [Skill](skills/mud/SKILL.md) · [Plugins](https://github.com/Mergemat/low-fidelity) · [License](#license)

## Give your agent a plugin idea

> Use https://mud.omarov.sh/ to build a reverb plugin where I can draw a room and drag a sound source and a stereo mic pair around inside it. Calculate the reflections from the walls as I move them, let me automate the positions in my DAW and save rooms as presets. Deliver a tested VST3.

The CLI installs the [MUD skill](skills/mud/SKILL.md). If your session is already open, read `~/.agents/skills/mud/SKILL.md` directly.

## Download MUD

| System | CLI | Plugin formats |
| --- | --- | --- |
| macOS | [Apple Silicon][arm-mac] · [Intel][intel-mac] | AU, VST3, standalone |
| Windows | [x64][win] | VST3, standalone |
| Linux | [x64][linux] · [ARM64][linux-arm] | VST3, standalone |

[arm-mac]: https://github.com/Mergemat/mud/releases/latest/download/MUD-CLI.zip
[intel-mac]: https://github.com/Mergemat/mud/releases/latest/download/MUD-CLI-macos-x64.zip
[win]: https://github.com/Mergemat/mud/releases/latest/download/MUD-CLI-windows-x64.zip
[linux]: https://github.com/Mergemat/mud/releases/latest/download/MUD-CLI-linux-x64.tar.gz
[linux-arm]: https://github.com/Mergemat/mud/releases/latest/download/MUD-CLI-linux-arm64.tar.gz

Extract the archive and run `MUD/bin/mud self-install` (Windows uses `mud.exe`). Add `~/.local/bin` to your PATH. The installer links the skill at `~/.agents/skills/mud`. See [build requirements](docs/PORTABLE.md) for your system. On Apple Silicon you can also run `curl -fsSL https://mud.omarov.sh/install.sh | sh` and use `mud update` for new releases.

## Make a plugin

```sh
mud init Glow
cd Glow
mud audition Sound.mud
mud build Sound.mud
mud validate Sound.mud --editor
```

The native products land in `dist/`. For a MIDI instrument start with `mud init Keys --kind instrument`. Set the [plugin version](skills/mud/products.md#plugin-version) in each project’s `mud.toml`.

Build [locally](docs/PORTABLE.md#local-targets) for the current machine or a specific target. For [GitHub Actions](docs/PORTABLE.md#github-actions), `mud init --ci` adds a workflow to your plugin repository. Once pushed, `mud ci build Sound.mud` collects all four desktop packages and validation reports.

For a native installer, run `mud package Sound.mud` on the target OS. See [installers and signing](skills/mud/products.md#installers-and-signing) for macOS PKG, Windows Setup, Linux DEB and publisher credentials.

## Plugins

Explore [C60](https://github.com/Mergemat/low-fidelity/tree/main/C60) for cassette saturation, [just grain](https://github.com/Mergemat/low-fidelity/tree/main/JustGrain) for granular synthesis and [Pitch Please](https://github.com/Mergemat/low-fidelity/tree/main/PitchPlease) for vocal tuning. [Low Fidelity](https://github.com/Mergemat/low-fidelity) publishes each plugin independently.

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

Edit the skill and its references in [skills/mud](skills/mud/). Run `cargo test --locked` for code changes.
See the [language spec](docs/SPEC.md),
[benchmark harness](docs/BENCH.md) and [site build](site/README.md).

## License

MUD and its examples use the [MIT License](LICENSE). You can sell plugins you make with MUD and keep your plugin source private. Include the MIT notice when distributing copies or substantial portions of MUD.

Development builds also support [CLAP and AAX](docs/PORTABLE.md#optional-formats). The native wrappers use JUCE. Check [JUCE’s licensing options](https://juce.com/get-juce/) before distributing a plugin. See [dependencies and distribution](docs/THIRD-PARTY.md) for details.
