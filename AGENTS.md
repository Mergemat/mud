# Wave

For an effect, start with the [authoring skill](guide/SKILL.md). Use `./wave` in this checkout, or the installed `wave` in a separate plugin project. The built-in editor is unstyled. Keep DSP in `.wave` and any custom view in a separate local file. Include a test for the sound you intended. Leave plugin installation to the owner.

For toolchain changes, read the [language spec](docs/SPEC.md) and [interface contract](docs/CONTRACT.md). Run `cargo test --locked`. For host or player changes, validate an actual bundle with `./wave validate examples/Lumen.wave --editor` or an exported player with `--web dist/Lumen.html --play`. Build the artifact first.
