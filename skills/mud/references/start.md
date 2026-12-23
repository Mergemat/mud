# Your first plugin

## Install MUD

Download the [CLI for your system](https://github.com/Mergemat/mud#download-mud). Extract it and run `MUD/bin/mud self-install` (Windows uses `mud.exe`). Use `~/.local/bin/mud` or add that bin directory to your user PATH. Run `mud guide` for the technical reference and `mud doctor` for the [native build tools](https://github.com/Mergemat/mud/blob/main/docs/PORTABLE.md).

The installer keeps releases, the bundled skill, SDK and render cache under `~/.local/share/mud`, shared by your projects.

To let your agent discover MUD across projects, copy or symlink the whole `~/.local/share/mud/current/skills/mud` directory to `~/.agents/skills/mud` for Codex, `~/.config/opencode/skills/mud` for OpenCode or `~/.claude/skills/mud` for Claude Code. A symlink follows updates. Refresh a copy after updating. For a custom prefix, use the directory printed by the installer.

On Apple Silicon the following installer checks the archive digest. Install Apple’s Command Line Tools with `xcode-select --install` if needed.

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

This gain stage fits in `Sound.mud`. As you add independent stages, keep the signal path here and move their implementations into [DSP modules](language.md#dsp-modules) under `dsp/`.

Open `Sound.mud`. Keep its generated plugin code and parameter. Replace only `process` to expose the difference between input and output.

```mud
process {
    let wet = input * amount;
    observe difference = input - wet;
    output = wet;
}
```

```sh
mud check Sound.mud
mud explain Sound.mud
mud render Sound.mud --signal sine --set amount=1 --tap difference --out out/difference.wav
```

The tap should be silent at unity. Repeat with `--set amount=0.5` and a new output path. Half the input should now reach the tap. The editor and host still control `amount` through the same ID.

## Hear the change

```sh
mud test Sound.mud
mud render audition Sound.mud --set amount=0.5 --out out/first
```

Listen to `out/first/clip.wav`. The loudness-matched pair should sound alike because only level changed. In the raw render, halving the amplitude lowers the level by 6.02 dB. To try your own recording, run `mud render audition Sound.mud --input vocal.wav --out out/vocal`.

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

## Enter a project

Check `mud --version` and respect project pins. Run `mud doctor` for missing tools. Use the [CLI archive](https://github.com/Mergemat/mud#download-mud) for the machine. Apple Silicon installations also support `mud update --check`.

For existing projects, read `mud.toml` and use the actual entry filename. For a new project, choose the routing before writing DSP.

| Plugin | Start | Input |
| --- | --- | --- |
| Effect | `mud init Orbit` | Audio, with optional MIDI and sidechain |
| Synth or sampler | `mud init Keys --kind instrument` | MIDI, no audio input |
| Free-running source | `mud init Drone --kind generator` | No audio or MIDI input |
| Analyzer | `mud init Scope --kind analyzer` | Audio |

Inside the project run `mud check Sound.mud`. Read the routing and controls with `mud inspect Sound.mud --fields kind,params.id,params.default,workload`. An effect controlled by MIDI still needs its audio input. Test a synth with notes over silence using `mud search --docs "Play instruments and exercise external inputs"`.

Keep the four-character plugin code, parameter IDs and choice values stable across revisions. Assign a fresh code to a separate product. Change a host label independently of the ID. Set `vendor` and the plugin’s own `version` in `mud.toml`. Check with `mud inspect Sound.mud --fields name,vendor,kind,plugin_version`. For a large edit inspect callers with `mud references Sound.mud amount` before changing a declaration.
