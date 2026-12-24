# MUD

**Build native audio plugins with your coding agent.**

Describe the effect or instrument you want in your DAW. Your agent writes the DSP in [`.mud`](docs/SPEC.md), designs the editor in `.mudx`, and uses the MUD CLI to test the plugin and build it as a VST3 or Audio Unit.

## Get started

Install MUD on Apple Silicon or Linux (x64 and arm64). Native plugin builds require macOS.

```sh
curl -fsSL https://mud.omarov.sh/install.sh | sh
```

Or paste this prompt into your coding agent.

```text
Set up MUD from https://mud.omarov.sh/ and read its bundled skill.
```

The [release](https://github.com/Mergemat/mud/releases/latest) includes the compiler. For a source checkout, install [Blood 0.0.21](https://github.com/anomalyco/blood/tree/v0.0.21#get-started) and run `./mud guide`.

## Inside a plugin

[Orbit](tests/plugins/Orbit.mud) is a saturator with two automatable parameters. Its [editor](tests/plugins/orbit/View.mudx) maps horizontal movement to drive and vertical movement to mix. Its [test](tests/plugins/Orbit.test.json) checks that moving drive at 0% mix leaves the dry signal unchanged.

[Agent skill](skills/mud/SKILL.md) · [Build instructions](docs/PORTABLE.md) · [Examples](skills/mud/examples) · [License](LICENSE)
