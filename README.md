# MUD · Native audio plugins for coding agents

MUD is an open-source language and toolkit for building native audio effects and instruments with coding agents. Write real-time DSP in `Sound.mud` and build the editor in `View.mudx` with interactive controls, Canvas and GPU shaders. Declare a parameter once and use it in the processor, editor, DAW automation and presets.

The CLI lets an agent test the plugin as it builds. It can measure an impulse response, compare loudness-matched renders, check how automation changes the sound and open the compiled plugin in a test host. Use `mud analyze` for a WAV, a sample expression or a complete offline experiment in a [MUD measurement plan](skills/mud/references/audio.md#measurement-plans).

[Website](https://mud.omarov.sh/) · [Releases](https://github.com/Mergemat/mud/releases/latest) · [CI](https://github.com/Mergemat/mud/actions/workflows/mud.yml) · [Skill](skills/mud/SKILL.md) · [Plugins](https://github.com/Mergemat/low-fidelity) · [License](#license)

## Give your agent a plugin idea

> Use https://mud.omarov.sh/ to build a reverb plugin where I can draw a room and drag a sound source and a stereo mic pair around inside it. Calculate the reflections from the walls as I move them, let me automate the positions in my DAW and save rooms as presets. Deliver a tested VST3.

Run `mud guide` for the [technical reference](skills/mud/references/reference.md). Try `mud search --docs make a processor` for a walkthrough and `mud lang` to see how the same gain control runs per sample and per FFT hop. The CLI includes every topic offline. The [agent skill](skills/mud/SKILL.md) provides the workflow across projects.

```sh
mud guide
mud commands
mud search spectral peaks
mud describe analyze spectrum
mud describe analyze spectrum --full --json
mud describe --errors
```

Use `mud describe COMMAND` to see an example invocation, options and result fields. To try the gain control on a demo signal, run the following commands. The trial compares an expression against the original without changing files. The matrix measures 16 rate and buffer combinations. On macOS it runs in real time by default and takes about five minutes. Add `--unpaced` for a faster stress test.

```sh
mud init Glow
cd Glow
mud explain Sound.mud
mud render audition Sound.mud --set amount=0.5
mud try Sound.mud --expr 'input' --compare --bench
mud bench Sound.mud --matrix --automate
```

For a stereo FFT stage and an alignment check, run `mud search --docs "Stereo spectral processing"`.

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

Extract the archive and run `MUD/bin/mud self-install` (Windows uses `mud.exe`). Add `~/.local/bin` to your PATH. The command links to a per-user installation in `~/.local/share/mud`. Releases, the skill, the SDK and render cache live there. MUD leaves shell profiles and agent settings alone. See [installation and build requirements](docs/PORTABLE.md#cli-archives). On Apple Silicon you can also run `curl -fsSL https://mud.omarov.sh/install.sh | sh` and use `mud update` for new releases.

To make MUD discoverable across projects, copy or symlink the entire bundled directory (including `references/`) `~/.local/share/mud/current/skills/mud` to `~/.agents/skills/mud` (Codex), `~/.config/opencode/skills/mud` (OpenCode) or `~/.claude/skills/mud` (Claude Code). Symlinks follow updates. Then run `mud guide`.

## Make a plugin

```sh
mud init Glow
cd Glow
mud render audition Sound.mud
mud build Sound.mud
mud validate Sound.mud --editor
```

The native products land in `dist/`. For a MIDI instrument start with `mud init Keys --kind instrument`. Set the [plugin version](skills/mud/references/products.md#plugin-version) in each project’s `mud.toml`.

Build [locally](docs/PORTABLE.md#local-targets) for the current machine or a specific target. For [GitHub Actions](docs/PORTABLE.md#github-actions), `mud init --ci` adds a workflow to your plugin repository. Once pushed, `mud ci build Sound.mud` collects all four desktop packages and validation reports.

For a native installer, run `mud package Sound.mud` on the target OS. See [installers and signing](skills/mud/references/products.md#installers-and-signing) for macOS PKG, Windows Setup, Linux DEB and publisher credentials.

## Plugins

Explore [C60](https://github.com/Mergemat/low-fidelity/tree/main/C60) for cassette saturation, [just grain](https://github.com/Mergemat/low-fidelity/tree/main/JustGrain) for granular synthesis and [Pitch Please](https://github.com/Mergemat/low-fidelity/tree/main/PitchPlease) for vocal tuning. [Low Fidelity](https://github.com/Mergemat/low-fidelity) publishes each plugin independently.

## Analyze audio

Use `mud render` to generate or process audio, `mud analyze` to measure it, `mud test` for regressions and `mud bench` for callback timing. The specialist commands now live under `render` and `analyze`. For example, use `mud render audition Sound.mud` and `mud analyze spectrum take.wav`.

For several inputs or a custom metric, save this as `Checks.mud`. The pipe `|>` passes its left side as the first argument. Arithmetic runs before a pipe, so the last line measures the RMS of the difference.

```mud
measure {
    for i in 0..inputCount {
        let dry = read(i);
        let wet = dry |> render(64) |> samples;
        report difference_rms = wet - samples(dry) |> rms;
    }
}
```

```sh
mud check Checks.mud
mud analyze Checks.mud --plugin Sound.mud --input a.wav --input b.wav --save out/results.json
mud search --docs "Measurement plans"
```

The [periodic signal experiment](verification/analysis/Periodic.mud) generates its own stimuli, fits resonances and measures modulation, transients and discontinuities. It assumes a processor that retunes sustained input to equal temperament. The results are signal measurements. Audition the actual material before drawing conclusions about sound quality.

## Find a capability

```sh
mud search stereo phase
mud analyze spectrum --help
mud search analyze spectrum coherence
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
