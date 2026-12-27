# MUD CLI & Testing Reference

Interactive terminals show grouped help and color-coded results. Pipes, recognized agent and CI environments, a nonempty `NO_COLOR`, and `TERM=dumb` keep plain text. Use `--json` for structured results and `--format=compact` for short diagnostics.

Use `mud` for the everyday commands or `mud --help-all` for the complete list.
Each command accepts `-h` or `--help`. Run `mud guide list` for the offline topic index.

## Global flags & exit codes

Global output flags work before or after the command.
- `--json` — machine-readable JSON on stdout for supported commands. Read `error.code` and `error.message` on diagnostic failures. A failing test suite reports its cases and counts.
- `--format=tty|compact|json` — diagnostic format (`tty` with source carets, `compact` single-line, `json`).
- `--quiet` / `-q` — suppress non-essential status lines.
- `-V` / `--version` — print the installed CLI version.

Exit codes: `0` success · `1` setup, compile, runtime, audio, or test failure · `2` CLI usage error (unknown verb/flag, missing operand, bad number, or `--case` matching 0 cases).

## Command guides

Use the guide shipped with the running binary for defaults, options and examples.
Each topic also accepts `--json` and returns `topic` and `content`.

| Topic | Look up |
|---|---|
| `mud guide overview` | Starter effect and development workflow |
| `mud guide spectral` | STFT settings, stage storage and latency |
| `mud guide errors` | Diagnostic codes and fixes |
| `mud guide traps` | Common DSP and verification mistakes |
| `mud guide lang` | Language syntax and DSP recipes. Use `mud guide lang list` for all signatures or `mud guide lang NAME` for a lookup or search. |
| `mud guide project` | Project creation, `check`, `lint`, `map`, `show`, global options and LSP |
| `mud guide render` | `generate`, `render`, `audition`, signals, parameter automation, MIDI and latency alignment |
| `mud guide analyze` | Waveform zoom, spectrogram ranges, WAV comparison, harmonic measurements and impulse response |
| `mud guide test` | Test selection, invariants and suite schema |
| `mud guide perf` | `bench`, callback budgets and DSP optimizations |
| `mud guide ui` | Native scenes and WGSL compilation |
| `mud guide build` | Toolchain setup, desktop builds, portable exports and validation |

## Inspecting a plugin

`mud map --json` lists parsed declarations. Filter by `--kind param`, `state`, `fn` or `spectral`. Run `mud check` to validate types and attached views. In a project, use `mud show NAME` to inspect a declaration or `mud show` for the compiled plugin.

For choice controls, map uses `ty: "Choice"` and show uses `unit: "Choice"`. In show JSON, `default` on a plugin parameter and `default_val` on a single parameter are numeric. `default_choice` is the selected label and `choices` lists each label and value.

## Rendered MIDI

`mud render --json`, `mud audition --json` and the audition's `report.json` include `midi_events`. Each event has a zero-based input `frame`, a MIDI `status` byte including channel, a `number` (note or controller) and a 7-bit `value`. Audio latency alignment leaves MIDI timestamps on the input timeline. WAV files contain audio only.

## `mud lint [FILE...] [--suite JSON]`

Defaults to `Sound.mud` in a project. Lint follows DSP calls from `process` without editing files or rendering audio. Lint also reads each plugin’s sibling `<Stem>.test.json` if present. Pass `--suite JSON` with a single plugin to override discovery. Use `mud check` for views and plugin code collisions.

| Rule | What to inspect |
|---|---|
| `unused_param` | The DSP never reads this control. Live and offline quality selectors count as reads. |
| `shadowed_param` | A local `let` hides a plugin parameter of the same name. Rename the local. |
| `assertless_test` | A test renders audio without checking a known `expect` metric or a band limit (`gain_db` or `outside_db` with `hz`). Checks in `windows` count. |
| `unused_fn` | No call from `process` reaches this helper or spectral stage. Shared files may define extra helpers. |
| `unused_local` | A local binding is never read. Prefix intentional discards with `_`. |
| `unused_pure_result` | A standalone expression like `tanh(x)` discards its result. Use the result in the signal path. |
| `unused_delay` | The delay has no reader or writer. |
| `unwritten_delay` | The delay only returns silence. Feed it with `.push(x)`. |
| `unread_delay` | The delay receives samples but nothing reads them. Check `.at(time)`. |

Warnings exit 0 and stay visible with `-q`. Use `mud lint --json` for `checked`, `warnings` and `findings`. Each finding includes `rule`, `severity`, `file`, `line`, `column`, `message` and `suggestion`. DSP compilation errors exit 1.

## `mud.toml`

```toml
name = "Prism"
version = "0.1.0"
vendor = "MUD"
kind = "effect"
```

`mud new` writes the project manifest. Use `--instrument` or `--generator` to create the corresponding starter.

## `.test.json` schema

Use an array of cases. The [compressor example](../SKILL.md) runs against the bundled DSP. Generated test signals use seed 1. Time windows are in seconds. Audio measurements use the selected window, while latency and faults refer to the whole render. Set explicit fault bounds to require zero faults in a custom case.

| Field | Default | Meaning |
|---|---|---|
| `name` | `"unnamed"` | Case label (matched by `--case`) |
| `signal`, `freq`, `amp`, `rate`, `seconds`, `block` | `"sine"`, `1000`, `0.5`, `48000`, `1.0`, `128` | Stimulus & block size |
| `align`, `offline`, `tap` | `false`, `false`, `null` | Latency compensation, bounce selectors, `tap("name", ...)` observation |
| `set`, `at` | `[]`, `[]` | Parameter settings & timed events (`"0.5:mix=0"`, `"0.1:@note60=110"`) |
| `expect` | `{}` | Metric bounds `[min, max]`: `rms`, `rms_dbfs`, `peak`, `peak_dbfs`, `lufs`, `true_peak_dbtp`, `correlation`, `clipped_samples`, `latency_samples`, `faults` |
| `bands` | `[]` | `[{"hz":[lo,hi], "gain_db":[lo,hi], "outside_db":[lo,hi]}]` |
| `windows` | `[]` | `[{"start":s0, "end":s1, "expect":{...}, "bands":[...]}]` |
