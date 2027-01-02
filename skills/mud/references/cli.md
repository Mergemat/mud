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
| `mud guide overview` | Workflow, minimal Blood plugin, and core CLI commands |
| `mud guide dsp` | `mud` Blood DSP library: filters, delays, oscillators, STFT, convolver, oversampling |
| `mud guide params` | `PluginSpec`, `Param` constructors, smoothing, choices, MIDI, sidechain, presets |
| `mud guide ui` | Declarative Blood native UI (`mud.View`) and WGSL GPU shaders |
| `mud guide testing` | Built-in invariants, `.test.json` suites, audition, and analysis tools |
| `mud guide perf` | Zero-alloc real-time rules, callback benchmarking, and CPU budgets |

## Inspecting a plugin

Run `mud check` to compile Blood plugins, validate `PluginSpec` metadata, check custom views and WGSL shaders, and verify plugin code uniqueness. In a project, use `mud show` for the compiled plugin metadata or `mud show PARAM_ID` to inspect a single parameter.

For choice controls, `show` uses `unit: "Choice"`. In `show --json`, `default_val` is numeric, `default_choice` is the selected label, and `choices` lists each label and value.

## Rendered MIDI

`mud render --json`, `mud audition --json` and the audition's `report.json` include `midi_events`. Each event has a zero-based input `frame`, a MIDI `status` byte including channel, a `number` (note or controller) and a 7-bit `value`. Audio latency alignment leaves MIDI timestamps on the input timeline. WAV files contain audio only.

## `mud lint [FILE...] [--suite JSON]`

Defaults to `src/plugin.blood` in a project. Lint checks plugin metadata hygiene (such as duplicate/missing labels, range bounds, or smoothing configuration) and verifies each plugin's sibling `<Stem>.test.json` (or `plugin.test.json` in a project) for assertless test cases. Pass `--suite JSON` with a single plugin to override discovery.

Warnings exit 0 and stay visible with `-q`. Use `mud lint --json` for `checked`, `warnings` and `findings`. Each finding includes `rule`, `severity`, `file`, `line`, `column`, `message` and `suggestion`. Compilation errors exit 1.

## `mud.toml`

```toml
name = "Prism"
version = "0.1.0"
vendor = "MUD"
kind = "effect"
```

`mud new` writes the project manifest alongside `src/plugin.blood` and `plugin.test.json`. Use `--instrument` or `--generator` to create the corresponding starter.

## `.test.json` schema

Use an array of cases. Generated test signals use seed 1. Time windows are in seconds. Audio measurements use the selected window, while latency and faults refer to the whole render. Set explicit fault bounds to require zero faults in a custom case.

| Field | Default | Meaning |
|---|---|---|
| `name` | `"unnamed"` | Case label (matched by `--case`) |
| `signal`, `freq`, `amp`, `rate`, `seconds`, `block` | `"sine"`, `1000`, `0.5`, `48000`, `1.0`, `128` | Stimulus & block size |
| `align`, `offline`, `tap` | `false`, `false`, `null` | Latency compensation, bounce mode (`ctx.offline`), named tap observation |
| `preset`, `set`, `at` | `null`, `[]`, `[]` | Factory preset name or `.mudpreset` path, parameter overrides (`"mix=0.5"`), & timed events (`"0.5:mix=0"`, `"0.1:@note60=110"`) |
| `expect` | `{}` | Metric bounds `[min, max]`: `rms`, `rms_dbfs`, `peak`, `peak_dbfs`, `lufs`, `true_peak_dbtp`, `correlation`, `clipped_samples`, `latency_samples`, `faults` |
| `bands` | `[]` | `[{"hz":[lo,hi], "gain_db":[lo,hi], "outside_db":[lo,hi]}]` |
| `windows` | `[]` | `[{"start":s0, "end":s1, "expect":{...}, "bands":[...]}]` |
