# MUD

For plugins, use [the authoring skill](guide/SKILL.md) and `./mud` in this checkout. Test the intended sound. Leave installation to the owner.

For manual changes, edit the topic under `guide/`. `mud guide book --json --full` supplies the [site](site/README.md).

For toolchain changes, read the [language spec](docs/SPEC.md) and [interface contract](docs/CONTRACT.md). Run `cargo test --locked`. For host or player changes, validate an actual bundle with `./mud validate examples/Lumen.mud --editor` or an exported player with `--web dist/Lumen.html --play`. Build the artifact first.
