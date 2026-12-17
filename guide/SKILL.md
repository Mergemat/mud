---
name: mud
description: Create, edit, measure or package MUD audio plugins and their MUDX editors.
---

Start an empty folder with `mud init`. Keep existing plugin codes and parameter IDs stable. Ask `mud guide TERM` for one topic or `mud describe COMMAND FIELD` for result paths.

- Sound lives in `Sound.mud`. After edits run `mud test Sound.mud`. Add an audible target with `mud guide tests`. Compare `mud audition Sound.mud` clips.
- Draw in `View.mudx`. See `mud guide knob` for input and `mud guide meter` for engine measurements. Check `mud snapshot Sound.mud`. Verify GPU output with `mud guide rehearse`.
- For delivery use `mud guide build` or `mud guide web`. Validate the artifact. Install only when requested.

Use the project’s entry filename. Select small results with `--fields` and save large ones with `--save FILE`.
