# MUD CLI & Testing Reference

## Global flags & exit codes

Global flags work before or after any verb:
- `--json` — machine-readable JSON on stdout (and structured `{"ok":false,"error":{...}}` on errors).
- `--format=tty|compact|json` — diagnostic format (`tty` with source carets, `compact` single-line, `json`).
- `--quiet` / `-q` — suppress non-essential status lines.
- `-V` / `--version` — print the installed CLI version.

Exit codes: `0` success · `1` compile, runtime, audio, or test failure · `2` CLI usage error (unknown verb/flag, missing operand, bad number, or `--case` matching 0 cases).

## Verbs

- `mud init [DIR] [--name N] [--code C] [--vendor V] [--kind effect|instrument|generator]`
  Writes `Sound.mud`, `Sound.test.json`, and `mud.toml`.
- `mud new FILE.mud [--code C]`
  Creates a standalone `.mud` saturator starter with a fresh 4-char code.
- `mud check FILE.mud [MORE.mud...]`
  Compiles all files and checks case-insensitive plugin code collisions.
- `mud explain FILE.mud [--symbol NAME]` (`inspect` alias)
  Prints params, choices, smoothing, latency breakdown (`os` + `spectral`), spectral stages, observations, capabilities, and kernel hash.
- `mud symbols FILE.mud [--query TEXT]`
  Lists declared `param`, `state`, `fn`, and `spectral` symbols with `file:line`.
- `mud render FILE.mud [options]`
  Flags: `--out WAV`, `--input WAV`, `--signal S`, `--seconds N`, `--rate HZ`, `--freq HZ`, `--amp A`, `--seed N`, `--tail SEC`, `--block N`, `--bpm BPM`, `--sidechain WAV`, `--set ID=VAL` (repeatable), `--at SEC:TGT=VAL` (repeatable), `--tap OBS`, `--align`, `--offline`.
- `mud render generate SIGNAL --out WAV [--seconds N] [--rate HZ] [--freq HZ] [--amp A] [--seed N]`
  Generates a stereo IEEE-float WAV (`sine`, `impulse`, `demo`, `sweep`, `noise`, `stereo-noise`, `pink`, `two-tone`, `square`, `silence`).
- `mud render audition FILE.mud --out DIR [render flags]`
  Always latency-aligned; writes `dry.wav`, `wet.wav`, `matched.wav`, `diff.wav`, `spectrum.png`, `spectrogram.png` (wet vs dry diff: orange=boost, blue=cut), and `report.json`.
- `mud analyze WAV`
  BS.1770-4 integrated LUFS, 4× oversampled true peak (dBTP), peak/RMS dBFS, stereo correlation, clipped samples.
- `mud analyze spectrum WAV [--fft 4096] [--channel left|right|stereo] [--hz F1,F2] [--plot PNG|SVG]`
- `mud analyze spectrogram WAV [--against OTHER.wav] [--fft 1024] [--hop N] [--channel C] [--plot PNG]`
- `mud analyze harmonics WAV [--freq 1000] [--channel C] [--plot PNG]`
- `mud analyze response FILE.mud [--fft 8192] [--rate 48000] [--amp 1] [--set K=V]... [--hz F1,F2] [--plot PNG|SVG]`
- `mud analyze decay WAV [--period-ms M] [--start-ms M] [--plot PNG]`
- `mud analyze compare A.wav B.wav [--match WAV] [--difference WAV]`
- `mud test FILE.mud [--suite JSON] [--case NAME]`
  Runs 3 built-in invariants + auto-discovered `<Stem>.test.json`.
- `mud bench FILE.mud [--rate 48000] [--block 128] [--iterations 5000] [--set K=V]... [--automate] [--matrix]`
- `mud ui FILE.mud --out FILE.html|.d.ts` · `mud web FILE.mud --out FILE.html`
- `mud doctor` · `mud bootstrap [--tools .tools]` · `mud build FILE.mud [--out dist] [-j 6]` · `mud portable FILE.mud --out DIR` · `mud validate FILE.mud --dist dist`
- `mud guide [TOPIC|list]` · `mud lang [NAME|list]` · `mud describe VERB` · `mud lsp` · `mud serve`

## `mud.toml`

```toml
name = "Prism"
version = "0.1.0"
vendor = "MUD"
kind = "effect"   # effect | instrument | generator
```

## `.test.json` schema

Top-level JSON array of case objects:

| Field | Default | Meaning |
|---|---|---|
| `name` | `"unnamed"` | Case label (matched by `--case`) |
| `signal`, `freq`, `amp`, `rate`, `seconds`, `block` | `"sine"`, `1000`, `0.5`, `48000`, `1.0`, `128` | Stimulus & block size |
| `align`, `offline`, `tap` | `false`, `false`, `null` | Latency compensation, bounce selectors, `tap("name", ...)` observation |
| `set`, `at` | `[]`, `[]` | Parameter settings & timed events (`"0.5:mix=0"`, `"0.1:@note60=110"`) |
| `expect` | `{}` | Metric bounds `[min, max]`: `rms`, `rms_dbfs`, `peak`, `peak_dbfs`, `lufs`, `true_peak_dbtp`, `correlation`, `clipped_samples`, `latency_samples`, `faults` |
| `bands` | `[]` | `[{"hz":[lo,hi], "gain_db":[lo,hi], "outside_db":[lo,hi]}]` |
| `windows` | `[]` | `[{"start":s0, "end":s1, "expect":{...}, "bands":[...]}]` |
