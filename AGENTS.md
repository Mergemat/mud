# MUD

For an effect, start with the [authoring skill](guide/SKILL.md). Use `./mud` in this checkout, or the installed `mud` in a separate plugin project. Native UI uses compiled MUDX. Keep interaction in the same file with `mud guide canvas`. Test with `mud guide rehearse`. Start with `mud guide view` and `mud guide "signals UI"`. Keep DSP in `.mud` and any custom view in a separate local file. Include a test for the sound you intended. Leave plugin installation to the owner.

For toolchain changes, read the [language spec](docs/SPEC.md) and [interface contract](docs/CONTRACT.md). Run `cargo test --locked`. For host or player changes, validate an actual bundle with `./mud validate examples/Lumen.mud --editor` or an exported player with `--web dist/Lumen.html --play`. Build the artifact first.
