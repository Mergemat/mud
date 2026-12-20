# Your first plugin

## Install on Apple Silicon

Install Apple’s Command Line Tools with `xcode-select --install` if needed. The installer checks the archive digest and places the CLI and manual under `~/.local`.

```sh
curl -fsSL https://mud.omarov.sh/install.sh | sh
mud doctor
```

If the shell cannot find `mud`, add `~/.local/bin` to your PATH. The first `mud build` fetches JUCE, CMake and Ninja automatically. Use `mud setup` to download them ahead of time. See the [source and platform notes](https://github.com/Mergemat/mud#build-from-this-checkout) for other systems.

## Update MUD

Run `mud --version` to identify the CLI. On Apple Silicon, `mud update --check` compares the version and executable with the published release. Run `mud update` to install the CLI and manual in the same prefix. If the command is unavailable, run the installer above once. Rebuild source checkouts with Cargo.

## Make a processor

Start with one control. MUD creates a gain effect, an editor and a stable ID for your DAW.

```sh
mud init Glow
cd Glow
mud check Sound.mud
```

Open `Sound.mud`. Keep its generated plugin code. Replace just the `process` block with this soft clipper.

```mud
process {
    let drive = 1 + amount * 8;
    output = tanh(input * drive) / drive;
}
```

At higher amounts loud peaks round off sooner. Dividing by `drive` preserves the slope for quiet signals. Add `oversample 4;` above `process` to reduce aliasing.

## Hear the change

```sh
mud test Sound.mud
mud audition Sound.mud --out out/first
mud web Sound.mud --out Glow.html
open Glow.html
```

The audition folder includes `clip.wav` for a loudness-matched comparison. In the player, press play and drag Amount. Compare bypass with the processed signal, then try your own track. Choose a fresh folder for another audition.

## Knob and meter

The knob changes a parameter. The processor uses that value for each sample. The analysis engine measures the output and the view reads the result.

```mud
plugin Level "LvK1" {
    view "View.mudx";
    param trim: dB = 0dB in -24dB..12dB smooth 10ms;

    process {
        output = input * gain(trim);
    }

    analysis {
        level = peak(output);
    }
}
```

Save this separate example as `Level.mud` in a new folder. For its view see [Meter](views.md#meter). At +6 dB a −12 dBFS tone reaches −6 dBFS. The parameter also works when the editor is closed.

## Build for a DAW

```sh
mud build Sound.mud
mud validate Sound.mud --editor --capture out/native
```

On a configured Mac, open `out/native/au.png` and `out/native/vst3.png` to inspect the packaged editors. The plugins and standalone app are in `dist/`. Set `vendor` in `mud.toml` before building to choose the maker shown in Ableton Live. Review [distribution terms](https://github.com/Mergemat/mud/blob/main/docs/THIRD-PARTY.md) before sharing native plugins.
