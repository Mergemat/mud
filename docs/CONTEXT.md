# Measuring Wave's replies

`wave check` returns no text when the source is valid. When a measurement
is needed, ask for the decision first. For example, to check whether
processing kept the top octave while cutting a harsh band, compare aligned
audio and look at the two ranges directly.

```sh
wave compare dry.wav wet.wav --bands 3000..5000,11000..18500
wave spectrum wet.wav --channel stereo --hz 6000,16000 --fields points.hz,points.dbfs
wave spectrogram wet.wav --at 0.3,0.5 --hz 440,8200 --fields points.time_s,points.hz,points.dbfs
wave spectrogram wet.wav --plot time.png --save time.json --fields summary.loudest.time_s
```

The image answers where to investigate. Read a value from measured cells
or a comparison, since a pixel can represent several bins. `--json`
changes the format. `--fields` selects exact values. `--save` keeps the
detailed result on disk. `--full` alone lifts the default limit. An explicit
`--budget N` caps the result even with `--full`. If the details cannot fit,
Wave marks the summary or JSON as truncated. `--save` still writes the full
report. For a complete column, use `--full --fields points.dbfs`.

## Observed cost

The [measurement file](../reports/context.json) includes exact arguments,
exit codes and the executable hash. On this build, 70 of the 75 examples used a byte
budget. The largest of those replies was 956 bytes and their median
was 157 tokens with `o200k_base`. The remaining five commands requested
unbounded output. Ordinary results default to 1,024 bytes. Help, services,
generated files and attached media have their own contracts.

| Operation | Bytes | Tokens |
| --- | ---: | ---: |
| Valid source check | 0 | 0 |
| Invalid units diagnostic | 57 | 18 |
| Installed project landing page | 424 | 104 |
| Authoring skill | 2,337 | 552 |
| `guide delay` | 396 | 95 |
| `guide gestures` with a working dial | 762 | 191 |
| `guide assertions` for transition tests | 710 | 187 |
| `guide controls` for precise keyboard, pointer and ARIA behavior | 772 | 169 |
| `guide player-state` for timing and gain | 852 | 221 |
| `describe probe gain` | 57 | 16 |
| `describe probe gain --json --fields matches.path` | 70 | 21 |
| `describe compare bands.gain_db` | 33 | 11 |
| `describe spectrum phase` | 362 | 89 |
| `describe analyze lufs` | 175 | 54 |
| `guide meter` | 750 | 164 |
| `guide timeline` for playback checks | 819 | 207 |
| `guide layouts` for resizing and chart labels | 682 | 170 |
| `guide tail` for echo export | 416 | 107 |
| `describe snapshot` | 715 | 195 |
| `inspect Parallax.wave feedback` | 100 | 36 |
| Parallax overview | 274 | 132 |
| Parameter IDs and defaults as JSON | 152 | 59 |
| All Parallax metadata | 6,863 | 2,453 |
| One named author test | 95 | 30 |
| Maximum stereo leak over a test interval | 53 | 19 |
| Peak of one stress replay | 44 | 16 |
| Level summary | 488 | 256 |
| Peak, RMS, LUFS and true peak as JSON | 138 | 60 |
| Complete levels and time history as JSON | 60,048 | 23,725 |
| Full text levels | 56,690 | 21,979 |
| Same text with `--budget 2200` | 528 | 264 |
| Full levels with `--json --full --budget 2200` | 900 | 353 |
| Stereo spectrum summary | 521 | 282 |
| Four frequencies and levels as JSON | 158 | 67 |
| Complete stereo spectrum | 385,026 | 164,829 |
| Spectrogram with automatic time sampling | 679 | 269 |
| Two matrix cells as JSON | 76 | 37 |
| Time of loudest window plus a saved matrix | 77 | 26 |

`--budget` counts UTF-8 bytes, including the final newline. Wave selects
a compact answer if the full output exceeds the specified size. The table
counts text returned to the caller, plus two explicitly opened files.
The five offline reference pages total 11,714 tokens. One section usually
answers a question about an operator or a measurement.

The earlier set of 61 bounded calls still has a median of 170 tokens. The
expanded set adds nine commands including several short field lookups.
The change in the overall median reflects this difference in workloads.

For editor work, `wave ui Parallax.wave --out Wave.d.ts` printed
4 tokens and wrote 1,082 tokens of typed declarations.
Opening the entire static HTML would cost 23,250 tokens.
A fresh editable view from `wave new View.html` is 519 tokens.
The last row in the table saved 961,875 measurements in a
16,154,695-byte JSON file. The CLI printed just the time and path.

The default profile for [MCP](MCP.md) exposes six tools, measured at
2,052 tokens for the definitions. Opting into all 24 tools costs
12,112 tokens. Use the CLI for occasional analysis if the complete
catalog would crowd out the task.

For the timing and memory cost of selected cells see
[the large file test](SPECTRAL.md#cost-of-a-lookup). For actual authoring
sessions see [the external project trials](AGENTS.md).

## Latency of a real recording

A separate [end-to-end timing run](../reports/analysis-speed.json) used
the ten-second Lumen audition at 48 kHz. Each measurement starts a new
process and includes opening the WAV, measuring the signal, writing any
artifact and receiving stdout. The table shows the median of 11 calls
after one warmup on an Apple M5 Pro. The script checks exact output
hashes and file contents across runs. These sizes are for Lumen's wet
output. The context audit above used the dry demo.

| Request | Median ms | Reply tokens | File bytes |
| --- | ---: | ---: | ---: |
| Two times and two frequencies | 3.67 | 104 | — |
| Spectrogram rectangle of 24 cells | 3.76 | 244 | — |
| Four stereo spectrum readings | 10.53 | 67 | — |
| LUFS, true peak, RMS and correlation | 18.63 | 58 | — |
| Full 1,875 × 513 matrix on disk | 31.58 | 26 | 16,541,599 |
| Spectrogram PNG | 68.74 | 21 | 668,757 |
| Compare two files and locate the largest shift | 82.35 | 40 | — |
| Stereo spectrum PNG | 88.24 | 11 | 671,413 |
| Dry, wet and residual PNG | 155.40 | 31 | 468,100 |

The default standalone spectrogram here uses a 1,024-point transform.
The audition's time plot uses 2,048 points. Specify the same FFT and
hop for comparisons between measurements. A file left on disk adds no
text to the reply. Opening an image later has its own cost.

For the authors’ actual terminal use, see [the shell output breakdown](AGENTS.md#where-the-replies-came-from).
It keeps isolated commands separate from combined calls and source listings.

## Find a result without running an effect

`wave describe spectrum phase` looks up field paths, example types and
options without opening a WAV. `wave describe analyze fields` lists
top-level keys. The command accepts case-insensitive path fragments.
Use the most specific match, for example `points.rl_phase_deg` with
`--channel stereo --hz 440,8000`. `[]` indicates an array. Layout
details, nulls and optional fields depend on the actual input. For a
machine-readable list request `--json --fields matches.path`.

[The index generator](../verification/fields.py) collects paths from
full CLI results and the release recorder. It excludes effect-specific
maps and user script bodies. The installed binary embeds only the
[lookup table](../src/result_fields.tsv), about 40 kB for 1,865 paths.
The table gives examples of observed results. It does not validate
arbitrary input. In a release workspace, record the extra bus checks alongside
the existing Lumen fixtures and verify the index.

```sh
mkdir -p out/validation/Keyed
./wave build examples/Keyed.wave --out out/framework
./wave validate examples/Keyed.wave --out out/framework --editor --json > out/validation/Keyed/validation.json
python3 -B verification/fields.py --exercise
```

`--exercise` also checks projected values against a separate walk of the
full JSON. We checked 3,375 columns including repeated paths across option
sets. Commands that build products, return timings or exercise live views
have separate tests.

## Why these interfaces

The measured [Ship nightly](SHIP.md) returned plain text by default.
On the tiny project, one definition lookup took 108 bytes, its JSON form
623 bytes, ordinary inspection 156 bytes and JSON inspection 5,176 bytes.
This is why the first Wave response is small even when the caller requests
JSON. The tasks and languages differ, so these are observations of output
size. They do not establish relative speed.

[Blood](https://github.com/anomalyco/blood) describes a compiler that
tracks individual definitions. Wave exposes source definitions,
references and transitive dependents through `inspect`, `references` and
`affected`. Wave still checks the program as a whole.
[Baku's agent guide](https://github.com/anomalyco/baku/blob/main/.opencode/skills/baku/SKILL.md)
demonstrates discovery by task and command. Wave's `guide TERM` and
`describe COMMAND` serve that purpose in an installed project. The
[authoring skill](../guide/SKILL.md) links these operations without
requiring agents to load the manuals or read generated artifacts.

## Reproduce

```sh
python3 -m venv /tmp/wave-context
/tmp/wave-context/bin/python -m pip install tiktoken==0.14.0
/tmp/wave-context/bin/python -B verification/context/run.py --wave target/release/wave
/tmp/wave-context/bin/python -B verification/context/analysis.py --wave target/release/wave
```

The first use may fetch tokenizer data. The script runs the CLI in a
temporary project, measures actual UTF-8 output including the final
newline and counts diagnostics on the error stream. Full JSON is measured
explicitly. The script checks selected values for truncation, verifies the
saved matrix dimensions and queries both MCP profiles. The tokenizer
is a reproducible proxy. Model-specific formatting, caching, reasoning,
tool input, audio and images can change real usage.
