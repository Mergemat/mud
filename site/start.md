# Your first plugin

MUD keeps the processor, interface, audio tests and plugin builds in one project. [Try a working delay](index.html#play) or [download the example projects](MUD-examples.zip) before installing anything.

## Install on Apple Silicon

Use Terminal on an Apple Silicon Mac. You’ll need Python 3.9 or newer and Apple’s Command Line Tools. If you need the compiler, run `xcode-select --install` and finish that installation first.

@@INSTALL@@

The [installer](install.sh) verifies the SHA-256 of the [CLI archive](MUD-CLI.zip) and installs the executable and manuals under `~/.local`. It leaves other programs and edited files alone. This is an ad hoc signed developer build. Use only a copy from a source you trust. If another program uses `mud`, choose a separate directory with `MUD_PREFIX` and use its absolute path.

```sh
export PATH="$HOME/.local/bin:$PATH"
mud doctor
```

If `plugin_deps` is false, run `mud setup` for the native plugin build tools. The first web build fetches a WebAssembly toolchain. These steps need an internet connection. To use the [VS Code extension](mud-language-0.1.0.vsix), choose **Extensions → Install from VSIX** and open a trusted project.

## Make a processor

```sh
mud init Glow
cd Glow
mud check Sound.mud
```

The starter has one gain control. Open `Sound.mud` and keep the four-character plugin code MUD generated. Replace only its `process` block with this soft clipper.

```mud
process {
    let drive = 1 + amount * 8;
    output = tanh(input * drive) / drive;
}
```

Turn `amount` up to round off loud peaks. The division keeps the gain close to unity for quiet sounds. Add `oversample 4;` above the block to reduce aliasing. [More on quality controls](#language-oversampling).

## Hear the change

```sh
mud test Sound.mud
mud audition Sound.mud --out out/first
mud web Sound.mud --out Glow.html
open Glow.html
```

The audition folder includes dry, processed and loudness-matched audio plus analysis plots. The web player runs the actual processor. Use bypass to hear the difference and load your own track to adjust the drive.

## Make it yours

Open `View.mudx` to change the controls. Drag the Amount row up or down to change `params.amount`. The `Drag` region handles input. Its children display the label and value. Run `mud guide style` for appearance, `mud guide headless` for gestures and `mud guide canvas` for drawing.

```sh
mud check Sound.mud
mud snapshot Sound.mud --out Glow.png
```

## Build for a DAW

```sh
mud build Sound.mud
mud validate Sound.mud --editor
```

Find the VST3, Audio Unit and standalone app in `dist/`. Set `vendor` in `mud.toml` before building to choose the maker name shown in Ableton Live. [Packaging and validation](#products) covers testing the real bundles. Review the JUCE licensing requirements and Apple’s distribution requirements before sharing native plugins.
