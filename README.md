# MUD

**Build native audio plugins with your coding agent.**

Describe the effect or instrument you want in your DAW. Your agent writes the DSP in [`.mud`](docs/SPEC.md), designs the editor in `.mudx`, and uses the MUD CLI to test the plugin and build it as a VST3 or Audio Unit.

## Get started

**macOS (Apple Silicon) and Linux (x64 or arm64)**

```sh
curl -fsSL https://mud.omarov.sh/install.sh | sh
```

**Windows x64** · Extract the [Windows ZIP](https://github.com/Mergemat/mud/releases/latest/download/MUD-CLI-windows-x64.zip) and run `.\MUD\bin\mud.cmd guide` in PowerShell. For DSP compilation, install [LLVM and the Visual Studio C++ build tools](https://github.com/anomalyco/blood/blob/HEAD/docs/windows-bootstrap.md#what-you-need).

Or paste this prompt into your coding agent.

```text
Set up MUD from https://mud.omarov.sh/ and read its bundled skill.
```

The [release](https://github.com/Mergemat/mud/releases/latest) includes the Blood compiler and agent skill. Native plugin builds require macOS. Windows and Linux support offline DSP and testing.

## Inside a plugin

[Orbit](tests/plugins/Orbit.mud) is a saturator with two automatable parameters. Its [editor](tests/plugins/orbit/View.mudx) maps horizontal movement to drive and vertical movement to mix. Its [test](tests/plugins/Orbit.test.json) checks that moving drive at 0% mix leaves the dry signal unchanged.

[Agent skill](skills/mud/SKILL.md) · [Build instructions](docs/PORTABLE.md) · [Examples](skills/mud/examples) · [License](LICENSE)
