# MUD

**Build native audio plugins in Blood with your coding agent.**

Describe the effect or instrument you want in your DAW. Your agent writes the DSP and optional native UI directly in **Blood** against the bundled `mud` library, verifies it with the MUD audio lab, and builds it as a CLAP, VST3, Audio Unit (AUv2), or Standalone app.

## Get started

**macOS (Apple Silicon) and Linux (x64 or arm64)**

```sh
curl -fsSL https://mud.omarov.sh/install.sh | sh
```

**Windows x64** · Extract the [Windows ZIP](https://github.com/Mergemat/mud/releases/latest/download/MUD-CLI-windows-x64.zip) and run `.\MUD\bin\mud.cmd guide` in PowerShell. For DSP compilation, install [LLVM and the Visual Studio C++ build tools](https://github.com/anomalyco/blood/blob/HEAD/docs/windows-bootstrap.md#what-you-need).

Or paste this prompt into your coding agent:

```text
Set up MUD from https://mud.omarov.sh/ and read its bundled skill.
```

The kit ships the `mud` CLI, the pinned Blood compiler, the bundled Blood DSP, CLAP runtime, and RGBA UI libraries (`lib/`), `mud-naga` (WGSL → Metal/SPIR-V), MIT `clap` + `clap-wrapper`, and `pluginval`. Everything builds and validates offline.

[Agent skill](skills/mud/SKILL.md) · [Build instructions](docs/PORTABLE.md) · [Native shaders](docs/SHADERS.md) · [Examples](skills/mud/examples) · [License](LICENSE)
