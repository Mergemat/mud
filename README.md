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

[Build VST3 plugins and standalone apps](docs/PORTABLE.md) on Windows, Linux and macOS. macOS also builds Audio Units. For Windows and Linux native builds, use the [latest successful main build](https://github.com/Mergemat/mud/actions/workflows/mud.yml?query=branch%3Amain+is%3Asuccess) until the release kits are updated.

## Inside a plugin

[Orbit](tests/plugins/Orbit.mud) is a saturator with two automatable parameters. Its [editor](tests/plugins/orbit/View.mudx) maps horizontal movement to drive and vertical movement to mix. Its [test](tests/plugins/Orbit.test.json) checks that moving drive at 0% mix leaves the dry signal unchanged.

[Agent skill](skills/mud/SKILL.md) · [Build instructions](docs/PORTABLE.md) · [Examples](skills/mud/examples) · [License](LICENSE)
