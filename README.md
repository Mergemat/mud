# MUD

Build an audio plugin from two files. `Sound.mud` processes the audio and publishes measurements. `View.mudx` draws a native editor and connects controls to host parameters. Hear it in a browser, measure it from the CLI and build VST3, AUv2 or standalone products.

[Website](https://mud-audio.vercel.app/) · [Manual](https://mud-audio.vercel.app/docs.html) · [Examples](examples) · [License](#license)

## Use an agent

Send your agent the [homepage](https://mud-audio.vercel.app/) and describe the sound.
[Agent setup](https://mud-audio.vercel.app/agent.md) covers installation and the [skill](guide/SKILL.md).

## Make a plugin

On Apple Silicon macOS with Apple’s Command Line Tools and Python 3.9 or newer, run the [installer](site/install.sh).

```sh
curl -fsSL https://mud-audio.vercel.app/install.sh | sh
mud init Glow
cd Glow
mud audition Sound.mud
```

Start with [one knob and a meter](https://mud-audio.vercel.app/docs.html#start-knob-and-meter). Compare the [processor](examples/Level.mud), [editor](examples/level/View.mudx) and [sound tests](examples/Level.test.json).

## Find one answer

Run `mud guide topics` to choose a chapter or ask for one topic directly. The [website](https://mud-audio.vercel.app/docs.html) renders the same CLI answers. Use `mud guide skill` for agent setup. The [topic index](https://mud-audio.vercel.app/llms.txt) links to individual answers.

```sh
mud guide knob
mud guide meter
mud guide spectral-quality
mud describe analyze peak
```

## Build from this checkout

With stable Rust and a C++17 compiler, run the first example from the project root. The launcher builds the CLI on first use.

```sh
./mud test examples/Level.mud
```

For native Mac builds run `python3 scripts/bootstrap.py`, then `./mud build examples/Level.mud`. See [portable builds](docs/PORTABLE.md) for Linux and Windows.

Edit manual topics in [guide](guide/). Run `cargo test --locked` for code changes.
See the [language spec](docs/SPEC.md),
[benchmark harness](docs/BENCH.md) and [site build](site/README.md).

## License

MUD and its examples use the [MIT License](LICENSE). You can sell plugins you make with MUD and keep your plugin source private. Include the MIT notice when distributing copies or substantial portions of MUD.

The native AU, VST3 and standalone wrappers use JUCE. Check [JUCE’s licensing options](https://juce.com/get-juce/) before distributing a plugin. See [dependencies and distribution](docs/THIRD-PARTY.md) for details.
