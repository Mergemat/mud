# Moving a Wave project to MUD

For earlier MUD projects, rename native `.tsx` files to `.mudx` and change
the `view` path. Leave existing processor filenames and plugin IDs in place.
New projects use `mud.toml` with `vendor = "My Studio"`. An existing `mud.json`
is still read when there is no TOML manifest.

Make a copy or commit your project before converting it. Keep the plugin
name, four-character code, parameter IDs, order and choice values. MUD
retains the original manufacturer code `Wave`, bundle ID prefix,
Audio Unit factory, bypass parameter ID and saved state format. The default
vendor label in a DAW is now MUD. A custom `vendor` in `mud.toml` takes
precedence.

1. Rename the processor and included files from `.wave` to `.mud`. Update
   `include` paths and the built-in `script` prefix from `wave:` to `mud:`.
   Keep `.test.json` files under their existing names.
2. Set the creator in `mud.toml`. To keep the old browser grouping
   use `vendor = "Wave"`.
3. In your editor and player scripts, replace the `Wave` API with `MUD`.
   For example `Wave.onSpectrum` becomes `MUD.onSpectrum` and `WavePlayer`
   becomes `MUDPlayer`. Apply the same change to presets, comparison,
   undo, test and type names. Regenerate declarations with `mud ui Name.mud --out MUD.d.ts`.
4. Run `mud init . --name Name` for your entry point. It keeps existing
   files. Update any instructions in `AGENTS.md` to use `mud` and
   `.agents/skills/mud/SKILL.md`. Update build scripts and environment
   variables from `WAVE_` to `MUD_`. Use `mud mcp` for agent tools with
   the `mud_` prefix. Use `mud lsp` or the MUD extension for editing.
5. Run `mud test Name.mud`, `mud build Name.mud` and
   `mud validate Name.mud --editor`. Export fresh players with `mud web`.
   Compare the old and new effects in a copy of a saved DAW session
   before replacing a plugin. The two builds share plugin identities.

Existing Wave commands and projects are left in place by the installer.
Reports recorded before the rename retain the original names and hashes.
