# Your first plugin

## Install MUD

Download the [CLI for your system](https://github.com/Mergemat/mud#download-mud). Extract it, run `MUD/bin/mud self-install` (Windows uses `mud.exe`) and add `~/.local/bin` to your PATH. The installer links the skill at `~/.agents/skills/mud`. Read `~/.local/share/doc/mud/SKILL.md` directly in a session that started before installation. Run `mud doctor` to check the [native build tools](https://github.com/Mergemat/mud/blob/main/docs/PORTABLE.md).

On Apple Silicon the installer checks the archive digest and installs the CLI and manual under `~/.local`. Install Apple’s Command Line Tools with `xcode-select --install` if needed.

```sh
curl -fsSL https://mud.omarov.sh/install.sh | sh
```

## Update MUD

Check the CLI with `mud --version`. On Apple Silicon use `mud update --check` and `mud update`. For other systems download the latest archive for the same architecture. Rebuild source checkouts with Cargo.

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
```

Listen to `out/first/clip.wav` for a loudness-matched comparison. To try your own recording, run `mud audition Sound.mud --input vocal.wav --out out/vocal`.

On macOS or Linux you can also run `mud web Sound.mud --out Glow.html`. Open the file in a browser, press play and drag Amount.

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
mud validate Sound.mud --editor
```

Look in `dist/` for the VST3, standalone app and, on macOS, Audio Unit. On Mac add `--capture out/native` to validation to save `au.png` and `vst3.png`. Set the maker and [plugin version](products.md#plugin-version) in `mud.toml`. Review [distribution terms](https://github.com/Mergemat/mud/blob/main/docs/THIRD-PARTY.md) before sharing native plugins.
