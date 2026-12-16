# Wave over MCP

Run `./wave mcp` from your project directory. Wave launches the [Python adapter](../agents/mcp.py) with `WAVE_BIN` pointing at the running CLI. Python 3.9 or newer and its standard library are sufficient for the adapter. Native operations use Wave's usual C++ toolchain and kernel cache.

The default profile exposes **six tools**. Use `./wave mcp --all-tools` for **24 tools**, including individual analysis commands, file generation, rendering, parameter sweeps and source queries. The server checks the selected list on every call. Tools outside the current profile return a JSON-RPC unknown-tool error.

For a subprocess client, set an absolute launcher path and working directory. To enable the full catalog, change the example's `args` to `["mcp", "--all-tools"]` and restart the server.

```json
{
  "command": "/absolute/path/to/wave/wave",
  "args": ["mcp"],
  "cwd": "/absolute/path/to/wave"
}
```

The [stdio transport](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio) uses one UTF-8 JSON-RPC message per line. Standard output carries protocol messages only. Clients can use [per-request metadata and discovery](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning) for `2026-07-28` or the [initialize handshake](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle) for `2025-11-25`, `2025-06-18` and `2025-03-26`. Use `tools/list` to fetch the active schemas. Close stdin to disconnect. Wave's separate `serve` command uses the API in [CONTRACT.md](CONTRACT.md).

## Try the six default tools

These are `tools/call` parameters. Send one at a time from the checkout. The [Trim processor](../examples/Trim.wave) has one gain parameter in dB. Use a fresh audition directory if you want to listen to the unadjusted output.

```json
{"name":"wave_skill","arguments":{"topic":"host"}}
{"name":"wave_inspect","arguments":{"path":"examples/Trim.wave"}}
{"name":"wave_inspect","arguments":{"path":"examples/Trim.wave","symbol":"trim"}}
{"name":"wave_probe","arguments":{"path":"examples/Trim.wave","hz":[997,3200],"db":[-24,-12],"vary":{"trim":[-6,0]},"together":true,"bpm":90,"plot":true}}
{"name":"wave_audition","arguments":{"path":"examples/Trim.wave","signal":"sine","seconds":1,"freq":1000,"set":{"trim":-6},"preview":"audio","out":"out/check"}}
{"name":"wave_listen","arguments":{"path":"out/check/wet.wav","offset":0.1,"seconds":0.5}}
{"name":"wave_test","arguments":{"path":"examples/Trim.wave"}}
```

- `wave_skill` provides the language and host reference. `wave_inspect` accepts a file or self-contained `source`. For one definition, request `symbol`. For a plugin, read the `params` array in declaration order. Each entry includes `id`, `default`, `min`, `max`, `unit` and `smooth_ms`.
- `wave_probe` measures stereo gain, phase and, for isolated tones, distortion. `hz` and `db` take arrays, even for one value. Omitting them selects reference tones below Nyquist at −12 dBFS. Levels are peak dBFS per tone. With `together`, Wave estimates the tones jointly. Check `input_peak` for summed levels above full scale. The example returns eight measurements from four runs.
- `wave_audition` aligns latency and compares dry and processed audio. Its matched A/B preview intentionally offsets a pure gain change. To hear raw attenuation, save a bundle and use `wave_listen` on `wet.wav`. Trim's wet peak should be about 0.2506. Omit `out` for a temporary audition.
- `wave_listen` returns clip metadata followed by an [MCP audio block](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) with `type: "audio"`, `mimeType: "audio/wav"` and base64 WAV bytes in `data`. It never opens local speakers.
- `wave_test` runs processor checks and any sibling `.test.json` suite. Set `case` to one unique authored name or `replay` to a stress ID. The `out` file preserves the selected audio.

Use `set` for fixed values in declared units and `vary` for lists of alternative values on other IDs. Wave tests every combination, resetting processor state between settings. For exact measurements use `fields` such as `["rows.0.left.gain_db","rows.0.right.phase_deg"]`. The native summary for multiple measurements includes `columns`, `groups_dbfs_settings` and up to eight rows in `table`. `rows_omitted` indicates additional results. Field paths index the full `rows` array.

In the default profile, `wave_inspect` uses a 1,024-byte budget for file and source summaries. Read `param_count` and `symbol_count` for the totals. The summary omits `symbols` and can return only the first parameters. If `params` contains fewer records than `param_count`, make another call with `offset` equal to the number already read and `limit` set to the desired page size. Explicit `offset` or `limit` requests full records including symbols. Pages keep the same parameter keys and report `selection.params.next` and `selection.symbols.next` independently. Start at offset zero to list symbols from the beginning.

An optional `bpm` simulates the host tempo from 1 to 1000 quarter notes per minute on probe, audition, render and sweep. Audition and render also accept timed changes, for example `"at":[{"seconds":0.5,"id":"@bpm","value":90}]`.

## Extended workflow with `--all-tools`

Use `wave_compare` with `bands` for up to 16 [passbands in Hz](FOCUS.md). An optional `fft` sets the same filter resolution as `wave_focus`. Add `window` pairs in seconds for individual time ranges. Results are ordered by band, then by window. Request `fields` to select values or whole columns.

To compare raw renders or extract a band, create the following files first.

```json
{"name":"wave_generate","arguments":{"signal":"sine","freq":1000,"amp":0.5,"seconds":1,"out":"out/dry.wav"}}
{"name":"wave_render","arguments":{"path":"examples/Trim.wave","input":"out/dry.wav","set":{"trim":-6},"out":"out/wet.wav"}}
{"name":"wave_compare","arguments":{"a":"out/dry.wav","b":"out/wet.wav"}}
{"name":"wave_compare","arguments":{"a":"out/dry.wav","b":"out/wet.wav","bands":[[700,1300],[0,24000]],"fields":["bands.gain_db"]}}
{"name":"wave_sweep","arguments":{"path":"examples/Trim.wave","input":"out/dry.wav","vary":{"trim":[-12,-6,0]},"plot":true}}
{"name":"wave_generate","arguments":{"signal":"impulse","seconds":2,"out":"out/impulse.wav"}}
{"name":"wave_render","arguments":{"path":"examples/Parallax.wave","input":"out/impulse.wav","tap":"echo","out":"out/echo.wav"}}
{"name":"wave_decay","arguments":{"path":"out/echo.wav","plot":true}}
```

`wave_sweep` compares peak, loudness and stereo measurements for parameter combinations on the same audio. `wave_decay` reports stereo energy crossings and candidate echoes from a finite recording. See [DECAY.md](DECAY.md) for the interpretation of incomplete tails. These tools and probe use the CLI's compact reports with a 1,600-byte budget. `fields` and `precision` access the full report before selection. Large grids can exceed the response limit. Request individual rows when needed.

### Audition a processor or isolate a band

The following calls work with the [Lumen example](../examples/Lumen.wave) and
the dry WAV from the listening test. By default, `wave_audition` and
`wave_focus` only return measurements. Set `preview` to `"audio"` or `"plot"`
to request one additional content block. Both tools clean up their temporary
workspace directories after a call.

```json
{"name":"wave_skill","arguments":{"topic":"spectral"}}
{"name":"wave_describe","arguments":{"command":"audition"}}
{"name":"wave_audition","arguments":{"path":"examples/Lumen.wave","preview":"audio"}}
{"name":"wave_audition","arguments":{"path":"examples/Lumen.wave","signal":"sine","freq":3200,"seconds":1,"preview":"plot","fields":["compare.spectral_change.rms_delta_db","compare.b.dynamics.warnings","plot"]}}
{"name":"wave_focus","arguments":{"path":"out/dry.wav","low":800,"high":1200,"offset":0.1,"seconds":0.5,"preview":"audio"}}
```

- **Audition** aligns processor latency and measures dry and wet audio.
  The default source is a ten-second demo. An explicit WAV uses the full input
  by default, and other generators default to two seconds. The plot shows
  changes between the two signals. The audio preview contains dry audio,
  a 100 ms gap, then wet audio at matched level when a match is available.
  Check `clip.order`, `clip.monitor_gain` and `compare.match_gain_db`.
  Gain changes can be audible in a raw render and nearly disappear after
  matching. The raw measurements remain available in `compare.a` and `compare.b`.
- **Focus** extracts a time range and a stereo frequency band. Its audio
  preview starts at the first sample of the selection. Its plot overlays
  the selected spectrum on the same time range from the input. The filter
  tapers over four FFT bins. See [FOCUS.md](FOCUS.md) for the meaning of
  `energy_share`, `source_peak_s` and the transition widths.
- **Audio limits** apply to the complete returned clip. A/B previews over
  96,000 frames retain equally long excerpts centered on each side and keep
  the gap. New cuts use a short fade. `clip` describes the native clip and
  `audio` describes the returned PCM16 WAV. In particular,
  `audio.each_frames`, `audio.gap_frames` and `audio.source_start_s` locate
  both parts. Focus previews end at three seconds, 96,000 frames or EOF.
- **Saving** is optional. Give `wave_focus` a new `.wav` path in `out`, or
  give `wave_audition` a new directory. The directory contains `dry.wav`,
  `wet.wav`, the full `clip.wav`, `matched.wav` when available, four PNGs
  and the full `report.json`. Even an existing empty directory is refused.
  Field selection and preview limits apply to the MCP response only.

### Ask for a plot or exact measurements

Nine tools support `plot`, `fields` and `precision`. They are `wave_analyze`,
`wave_compare`, `wave_spectrum`, `wave_spectrogram`, `wave_response` and
`wave_harmonics`, plus `wave_probe`, `wave_sweep` and `wave_decay`.
These examples use the WAVs generated in the extended workflow.

```json
{"name":"wave_analyze","arguments":{"path":"out/wet.wav","at":[0,0.45,0.95]}}
{"name":"wave_analyze","arguments":{"path":"out/wet.wav","fields":["history.loudest_momentary","history.rows.8.correlation"]}}
{"name":"wave_spectrogram","arguments":{"path":"out/wet.wav","at":[0.1,0.5],"hz":[1000,3200],"channel":"right","plot":true}}
{"name":"wave_spectrum","arguments":{"path":"out/wet.wav","against":"out/dry.wav","hz":1000,"fields":["hz","dbfs","hold_dbfs","reference.dbfs","reference.hold_dbfs"],"plot":true}}
{"name":"wave_compare","arguments":{"a":"out/dry.wav","b":"out/wet.wav","plot":true}}
{"name":"wave_compare","arguments":{"a":"out/dry.wav","b":"out/wet.wav","hz":[1000,3200,10000],"fields":["points"]}}
{"name":"wave_compare","arguments":{"a":"out/dry.wav","b":"out/wet.wav","fields":["spectral_change.rms_delta_db","spectral_change.bands","changes.timeline"]}}
{"name":"wave_response","arguments":{"path":"examples/Trim.wave","set":{"trim":-6},"hz":1000,"plot":true,"precision":5}}
{"name":"wave_spectrogram","arguments":{"path":"out/wet.wav","start_window":2,"start_bin":16,"max_windows":2,"max_bins":8,"fields":["dbfs","selection","summary.largest_change"]}}
```

- `plot: true` returns an MCP image block after the JSON text. The block has
  `type: "image"`, `mimeType: "image/png"` and base64 PNG bytes in `data`.
  The chart covers the full measurement even with `hz` or a narrow page.
  The default text includes `plot.width`, `plot.height` and `plot.bytes`.
  The adapter uses a private temporary directory and removes it after
  reading the image. There is no path argument or persistent image file.
- `fields` is a list of 1–24 dotted result paths. This option and
  `precision` also work on `wave_focus` and `wave_audition`. The response includes
  `ok` and the requested paths as literal keys. Array indexes are zero-based
  within the returned page. For example, `"dbfs.0.1"` picks the second bin
  in the first selected spectrogram window. Include `"selection"` for page
  metadata or `"plot"` for image dimensions when selecting fields.
- Compact reports use six significant digits. Explicit pages, points, scalar `hz` and
  `fields` retain the CLI's full precision by default. Set `precision` from
  3 to 15 to round floating-point results to that many significant digits.
  Frame counts and integer indexes are unchanged.
- For more detail, request `dynamics.timeline` from analyze, `summary.peaks`
  from spectrum, `summary.slices` from spectrogram, or `summary.bookmarks`
  from response. Harmonics shows up to four rows per table, row counts
  and the strongest overtone. Request `harmonics` and `alias_candidates`
  for the complete tables. See [spectral changes](BANDS.md) for the B−A
  level, energy redistribution and timing conventions used by compare.

### Read a moment in a WAV

Use `at` for seconds from the start of the file. Zero is valid. The end of the file is excluded. Point queries preserve your order and return a `points` array. For a single value, select a field such as `points.0.peak_dbfs` or `points.0.dbfs`.

- For **local levels**, give `wave_analyze` 1–64 times. Each result identifies the interval containing `requested_s`, including `start_s` and excluding `end_s`. It reports `left_dbfs`, `right_dbfs`, `peak_dbfs`, `rms_dbfs`, `correlation`, `width` and `momentary_lufs`. Momentary loudness uses the preceding 400 ms at the end of that interval. It can be null before enough audio arrives or during silence.
- For **whole-file levels and history**, omit `at`. Check `history.step_s`, `history.count` and `history.loudest_momentary`. The step is usually 50 ms and can grow to keep the history within 4,096 intervals. Request `history.rows.8` or another zero-based row through `fields`. Requesting `history.rows` returns all intervals if they fit the 48 KiB response limit.
- For **time and frequency**, give `wave_spectrogram` both `at` and `hz` arrays. Every time is paired with every frequency in list order, up to 64 pairs. Frequencies include DC and Nyquist. Each point includes `requested_s`, `requested_hz`, the nearest window's `frame`, `time_s` (center), `start_s` and `end_s`, and the closest `bin`, actual `hz` and level `dbfs`. If `covered` is false, the requested time falls outside that window. Check `gap_frames` and `unused_tail_frames`.

Omit both arrays to request a spectrogram page. The same native grid serves every page and point. For automatic edge coverage omit `hop` on both calls. For complete windows, pass the same `hop` on both calls. Match FFT, channel and source. The grid holds at most two million cells. The adapter requests at most 12 windows and 128 bins per page. With `fields` on a page, offsets are local to the page and `selection` maps them to source coordinates. See [edge and gap conventions](SPECTRAL.md#spectrogram).

Keep a narrow query small by selecting only the values needed to make the next decision.

```json
{"name":"wave_analyze","arguments":{"path":"out/wet.wav","at":[0.85],"fields":["points.0.peak_dbfs","points.0.momentary_lufs"]}}
{"name":"wave_spectrogram","arguments":{"path":"out/wet.wav","at":[0.85],"hz":[1000],"fields":["points.0.hz","points.0.dbfs","points.0.covered"]}}
```

## Full catalog

All 24 tools are available with `--all-tools`. Inputs use declared parameter units, Hz, seconds and zero-based offsets. Look up IDs, units, ranges and taps with `wave_inspect` first.

| Tool | Common arguments and results |
| --- | --- |
| `wave_capabilities` | No arguments. Returns the backend version, available tools, path rules and limits. |
| `wave_skill` | Read built-in help with `topic` set to `start`, `syntax`, `dsp`, `spectral`, `host`, `audio`, `ui` or `agent`. |
| `wave_describe` | Read help for a CLI `command` such as `spectrum`. Set `details` to true for the CLI arguments and defaults. Use `tools/list` for the MCP schemas. |
| `wave_check`, `wave_inspect` | Supply one of `path` or self-contained `source`. Check returns a summary. Inspect returns metadata or one optional `symbol` definition. |
| `wave_symbols`, `wave_graph` | Pass a plugin `path` for declarations or direct dependencies. Symbols accepts a name substring in `query`. |
| `wave_affected` | Give `path` and `symbol` for transitive dependents. Set `direct` to true for immediate users. |
| `wave_generate` | Write a new float stereo `out` from `signal`. Choose sine, impulse, sweep, noise, stereo-noise, pink, square, two-tone, silence or demo. Set `seed` for repeatability. |
| `wave_render` | Give plugin `path`, a fresh `out` and either `input` WAV or `signal`. Use `set`, `tap`, `at`, `tail` and `block` for parameters, observations, automation, decay and callback size. Set `align` to true to remove the plugin's reported latency. |
| `wave_audition` | Supply plugin `path` and optional render settings. Latency compensation is automatic. Choose `preview` and an optional new output directory in `out`. |
| `wave_focus` | Give WAV `path`, optional `offset`, `seconds`, `low`, `high`, `fft`, `preview` and a new WAV `out` if saving. The default passband spans DC through Nyquist. |
| `wave_listen` | Give WAV `path` and optional `offset` and `seconds`. Returns audio and clip metadata. |
| `wave_analyze`, `wave_compare` | Analyze WAV `path` with optional `at` times. Compare reference `a` with candidate `b` of equal rate and length, with optional `hz` frequencies. |
| `wave_spectrum`, `wave_spectrogram` | Measure one WAV `path`. Set `fft` and `channel`. Spectrum reports average and peak-hold levels. Use `against` for a same-rate reference WAV. Spectrogram accepts `hop` in samples and paired `at` and `hz` lists. |
| `wave_response` | Measure a plugin `path` with an impulse. Optional `rate`, `fft`, `channel`, `amp` and `set`. Nonlinear effects depend on stimulus level. |
| `wave_harmonics` | Use a steady tone WAV `path` with known fundamental `freq` to estimate THD and THD+N. |
| `wave_probe` | Measure a plugin `path` with arrays of `hz` and `db`. Optional `together`, `warmup`, `seconds`, `set`, `vary`, `rate`, `block` and `bpm`. |
| `wave_sweep` | Compare `vary` combinations on a plugin `path` with a fixed `input` WAV or generated `signal`. Optional `set`, `tail`, `seconds`, `rate`, `block` and `bpm`. |
| `wave_decay` | Measure activity, events and energy decay in a WAV `path`. Request `events` or `crossings` for detail. |
| `wave_bench` | Time native callbacks and compilation for `path`. Set `rate`, `block`, `iterations`, `set` and `automate`. Compare runs under matching conditions. |
| `wave_test` | With `path` alone, run the complete grid and sibling `.test.json`. Inspect `stress.initial`, `stress.target` and `stress.change_frame` through `fields`. To isolate a failure, set `replay` to a stress ID such as `48000/31/stereo`, or set `case` to an exact unique name from the suite. Optional `out` writes a new WAV of the selected passing case, or the highest peak stress run in a full test. |

For `wave_render` and `wave_audition`, use `tail: 12` and `trim_tail: -90` to scan twelve seconds of zero input for delayed sound. The extension ends after the last sample above −90 dBFS plus up to a quarter second. Both channels count. Choose a bound longer than the longest gap. Omit `trim_tail` for an exact duration.

Generated sources default to two seconds at 48 kHz, 1 kHz oscillator frequency and 0.5 amplitude. A render without a source uses a sine. For a WAV input the default is the entire file at its own rate. Use `offset` and `seconds` to select an input region and omit `amp`, `freq` and `seed`. A timed change such as `"at":[{"seconds":0.25,"id":"trim","value":-12}]` applies relative to the start of the render. A positive `tail` appends silence before processing. Render returns compact metrics. To inspect the full dynamics timeline or choose specific measurements, run `wave_analyze` on the output file with `fields`.

## Reading results efficiently

- Each call returns compact JSON in `content[0].text`. Starting with `2025-06-18` the same object is available in `structuredContent`. Tool failures set `isError` and carry `error.code`, `error.message` and source positions when available. Unknown methods, unknown tools and malformed envelopes use JSON-RPC errors.
- Inspect, symbols, graph and affected accept `offset` and `limit` (48 by default, 128 maximum). Each paged list or mapping has `selection.<field>` with `offset`, `count`, `total` and `next`. A null `next` means the last page. Graph keys are sorted.
- For one frequency, pass `"hz":1000` to spectrum or response. The result contains scalar values for the nearest FFT bin and its actual frequency. For exact consecutive bins, omit `hz` and use `start_bin` and `max_bins` (8 by default, 128 maximum). Check `selection.bins.next` for the next starting bin.
- Compare accepts a list of 1–64 frequencies from DC through Nyquist. Each `points` row includes `requested_hz`, actual `hz`, `bin`, stereo levels, residual and `delta_db`. A weak reference can make the change undefined. Use indexed fields such as `detail.hz.10` and `detail.delta_db.10` to check exact bins.
- Spectrum pages align `hz`, `dbfs` and `hold_dbfs` for both the measured
  WAV and its optional `reference`. The same page and scalar lookup apply to
  both. Request `reference.summary.peaks` in `fields` for the reference peaks.
  A plot includes both full spectra.
- Spectrogram pages return `dbfs[window][bin]`. Use `start_window` and `max_windows` (2 by default, 12 maximum) alongside the bin controls. Check `selection.windows.next` for the next page.
- Undefined quantities can be null. See [ANALYSIS.md](ANALYSIS.md) for measurement conventions.

## Boundaries

The working directory is the workspace. Absolute and relative paths must resolve inside it, including symlinks. Inputs must be regular `.wave` or `.wav` files. Wave's compiler confines includes and views to the plugin folder. In-memory source has a 65,536-character limit and cannot reference external files. A sibling test suite must stay in the workspace and fit in 256 KiB.

Generate and render require a new WAV output path. Test, focus and audition publish only with an explicit `out`. The adapter stages results inside the workspace, validates WAV files and links them into place without overwriting existing files. It creates a fresh directory for a saved audition and removes files it created if linking fails. The destination filesystem must support hard links. The adapter offers no raw argv, shell, editor script, package build or source mutation tool. Use a trusted launcher, compiler and private native cache. This is a local developer tool. The path checks assume another process is not swapping directories during a call.

- Native audio input is limited to 64 MiB and 5,760,000 frames. Generated durations and explicit render regions are limited to 30 seconds. Output including the tail is limited to 5,760,000 frames. Native rates span 8–192 kHz.
- Probe accepts up to 64 tones and 64 levels. Frequencies must be above DC and below Nyquist. Levels range from −140 to +12 dBFS. Probe and sweep accept up to eight varied parameters with up to 128 values each. Wave caps a run at 1,024 measurement rows and applies a total frame limit. A probe plot supports up to eight level and setting combinations.
- Listening seeks directly to the requested region of a mono or stereo RIFF WAV. It accepts 8/16/24/32-bit PCM and 32/64-bit float, including extensible headers and left-aligned significant bits. The preview preserves channels and rate, uses PCM16 and defaults to one second. Requests can specify up to three seconds. The returned clip ends at 96,000 frames or EOF, whichever comes first. Check `truncated`, `clipped_samples` and `non_finite`. Over-range values saturate and non-finite values become silence.
- Benchmarks allow 10–100,000 iterations and up to 50 million measured frames. Wave runs one backend command at a time with at most eight outstanding calls. `notifications/cancelled` stops a pending or running command. Each process has a 60-second deadline and bounded stdout and stderr.
- A request line may contain up to 256 KiB. A result's JSON payload may contain up to 48 KiB. Audio or an optional PNG up to 4 MiB travels in a separate content block within the same response.

## Tool discovery cost

These measurements compare the previous 21-tool adapter with the current profiles. The array columns cover only the compact `result.tools` JSON array. Byte counts use UTF-8 with ASCII escapes. The two response columns count all bytes on the wire for one `tools/list` result, including the JSON-RPC envelope, numeric ID 2, protocol metadata and final newline.

| Profile | Tools | Array bytes | Array tokens | Response bytes 2025-11-25 | Response bytes 2026-07-28 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Previous | 21 | 33,602 | 8,788 | 33,647 | 33,789 |
| Default | 6 | 6,678 | 2,052 | 6,723 | 6,865 |
| `--all-tools` | 24 | 45,600 | 12,112 | 45,645 | 45,787 |

The shared inputs have the same validation rules in both profiles. The default drops titles, per-field help and detailed output schemas. The array token counts use `tiktoken` 0.14.0, `o200k_base` and `encode_ordinary`. A client may reformat or cache definitions. Its model context usage and billing can differ. The [measurement script](../agents/tests/tool_cost.py) measures the current adapter or an existing executable. Only the optional `--tokens` flag needs the tokenizer.

```sh
python3 -B agents/tests/tool_cost.py
python3 -B agents/tests/tool_cost.py --live target/release/wave
# With tiktoken 0.14.0 installed in the chosen Python environment
python3 -B agents/tests/tool_cost.py --live target/release/wave --tokens
```

## Reproduce the tests

From the checkout root, run the isolated protocol tests with the system Python. The 25 tests use a fixture CLI and temporary workspaces. They exercise profile dispatch, parameter grids, tempo changes, cancellation, bounded audio, time and frequency queries, reference paging, malformed files and no-overwrite behavior.

```sh
python3 -B -m unittest discover -s agents/tests -v
```

The optional [interoperability test](../agents/tests/interop.py) uses the official Python SDK. It validates the six default tools and all 24 expanded tools in separate sessions. With `--live` it runs native gain and phase-inverting spectral plugins through the real launcher. It checks a multitone probe, setting sweeps, gain and latency, a 262,144-point spectrum overlay, decoded audio including a 192 kHz A/B clip, and a callback report. It verifies PNG checksums and pixels for eleven chart types, checks compact text sizes and tests exact field selection. Time lookups are compared with full meter rows, and a time-frequency query is checked against the corresponding matrix cell.

```sh
uv venv --python 3.12 .tools/agents/modern
uv pip install --python .tools/agents/modern/bin/python 'mcp==2.3.0'
.tools/agents/modern/bin/python -B agents/tests/interop.py
.tools/agents/modern/bin/python -B agents/tests/interop.py --live ./wave

uv venv --python 3.12 .tools/agents/client
uv pip install --python .tools/agents/client/bin/python 'mcp==1.30.0'
.tools/agents/client/bin/python -B agents/tests/interop.py
.tools/agents/client/bin/python -B agents/tests/interop.py --live ./wave
```

Skip environment creation and installation when those clients already exist. A built executable such as `target/release/wave` also works in place of `./wave`. Set `WAVE_ROOT="$PWD"` when testing current adapter sources with a previously built executable. Omit it to test the adapter embedded at build time. The test runs in a temporary project, directs the native cache there and removes the workspace on exit.

### Measurements at multiple rates and times

`wave_probe` accepts `rates` in place of `rate`, and `window` in place of `seconds` and `warmup`. Each interval is a [start, end] pair in seconds with an exclusive end.

```json
{"path":"Fx.wave","hz":[5100],"rates":[44100,48000],"window":[[0.003,0.015],[0.5,0.58]],"fields":["rows.1.left.gain_db","rows.3.left.gain_db"]}
```

The expanded catalog's `wave_compare` uses the same `window` pairs on equal-length WAVs. Use `fields` such as `windows.0.left_gain_db` or `windows.1.b.peak_dbfs` for exact values. Fields are selected in the CLI before the full measurement array reaches the adapter. See [audio measurements](../guide/audio.md).

`wave_decay` supports `period_ms` with optional `start_ms` for diffuse tails. The first eight intervals fit in the usual response. Request `fields` like `periods.0.balance_db` and `periods.13.centroid_hz` for exact values. See [decay measurements](DECAY.md).
