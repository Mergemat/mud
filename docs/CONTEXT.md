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
exit codes and the executable hash. On this build all 47 bounded examples
fit within 932 bytes. The median was 150 tokens with `o200k_base`.
The 1,024-byte default applies to ordinary results. Help, services,
generated files and attached media have their own contracts.

| Operation | Bytes | Tokens |
| --- | ---: | ---: |
| Valid source check | 0 | 0 |
| Invalid units diagnostic | 57 | 18 |
| Installed project landing page | 423 | 104 |
| Authoring skill | 1,715 | 403 |
| `guide delay` | 396 | 95 |
| `guide gestures` including a working dial | 821 | 205 |
| `guide assertions` for transition tests | 710 | 187 |
| `guide meter` | 750 | 164 |
| `inspect Parallax.wave feedback` | 100 | 36 |
| Parallax overview | 274 | 132 |
| Parameter IDs and defaults as JSON | 152 | 59 |
| All Parallax metadata | 6,863 | 2,434 |
| One named author test | 95 | 30 |
| Maximum stereo leak over a test interval | 53 | 19 |
| Peak of one stress replay | 44 | 16 |
| Level summary | 488 | 256 |
| Peak, RMS, LUFS and true peak as JSON | 138 | 60 |
| Complete levels and time history as JSON | 60,048 | 23,725 |
| Full text levels | 56,690 | 21,979 |
| Same text with `--budget 2200` | 528 | 264 |
| Complete levels requested with `--json --full --budget 2200` | 900 | 353 |
| Stereo spectrum summary | 522 | 282 |
| Four frequencies and levels as JSON | 158 | 67 |
| Complete stereo spectrum | 385,026 | 164,828 |
| Two matrix cells as JSON | 76 | 37 |
| Time of loudest window plus a saved matrix | 77 | 26 |

`--budget` counts UTF-8 bytes, including the final newline. Wave selects
a compact answer if the full output exceeds the specified size. It does
not pad the answer. The table counts text returned to the caller, plus
two explicitly opened files in the first few rows. The five offline reference
pages total 8,795 tokens. Consult one guide section at a time.

The last row saved 961,875 measurements in a 16,154,695-byte JSON file.
The default profile for [MCP](MCP.md) exposes six tools, measured at
2,027 tokens. Opting into all 24 tools costs 11,970 tokens for the tool
definitions. Use local CLI commands for an occasional analysis if those
extra schemas would take up the rest of a conversation.

For the timing and memory cost of selected cells see
[the large file test](SPECTRAL.md#cost-of-a-lookup). For actual authoring
sessions see [the external project trials](AGENTS.md).

## Why these interfaces

The measured [Ship nightly](SHIP.md) returned plain text by default.
On the tiny project, one definition lookup took 108 bytes, its JSON form
623 bytes, ordinary inspection 156 bytes and JSON inspection 5,176 bytes.
This is why the first Wave response is small even when the caller requests
JSON. The tasks and languages differ, so these are observations of output
size, not a speed ranking.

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
```

The first use may fetch tokenizer data. The script runs the CLI in a
temporary project, measures actual UTF-8 output including the final
newline and counts diagnostics on the error stream. Full JSON is measured
explicitly. The script checks selected values for truncation, verifies the
saved matrix dimensions and queries both MCP profiles. The tokenizer
is a reproducible proxy. Model-specific formatting, caching, reasoning,
tool input, audio and images can change real usage.
