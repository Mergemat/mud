# Wave over MCP

Run `./wave mcp` from the directory that contains the project you want the agent to use. Wave starts [the Python adapter](../agents/mcp.py) with `WAVE_BIN` pointing at the running CLI. The adapter needs Python 3.9 or newer and only uses the standard library. Native operations use Wave's usual C++ toolchain and kernel cache.

For a client that launches a subprocess, use an absolute path to the Wave launcher and set its working directory explicitly. This example assumes the checkout itself is the workspace.

```json
{
  "command": "/absolute/path/to/wave/wave",
  "args": ["mcp"],
  "cwd": "/absolute/path/to/wave"
}
```

The [stdio transport](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio) uses one UTF-8 JSON-RPC message per line. Standard output carries protocol messages only. Clients can use [per-request metadata and discovery](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning) for `2026-07-28` or the [initialize handshake](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle) for `2025-11-25`, `2025-06-18` and `2025-03-26`. Use `tools/list` to fetch the schemas. Close stdin to disconnect. Wave's separate `serve` command uses the internal API described in [CONTRACT.md](CONTRACT.md).

## Try a listening test

Send these `tools/call` parameters in order and await each response. Start with fresh output names. The [Trim example](../examples/Trim.wave) has a gain control in dB.

```json
{"name":"wave_inspect","arguments":{"path":"examples/Trim.wave"}}
{"name":"wave_generate","arguments":{"signal":"sine","freq":1000,"amp":0.5,"seconds":1,"out":"out/dry.wav"}}
{"name":"wave_render","arguments":{"path":"examples/Trim.wave","input":"out/dry.wav","set":{"trim":-6},"out":"out/wet.wav"}}
{"name":"wave_compare","arguments":{"a":"out/dry.wav","b":"out/wet.wav"}}
{"name":"wave_listen","arguments":{"path":"out/wet.wav","offset":0.1,"seconds":0.5}}
```

The wet peak should be about 0.2506. `wave_listen` returns clip metadata followed by an [MCP audio content block](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) with `type: "audio"`, `mimeType: "audio/wav"` and base64 WAV bytes in `data`. It never opens the local speakers. Use `wave_analyze` on the original float WAV for measurements.

## Ask for a plot or exact measurements

Six tools support `plot`, `fields` and `precision`. They are `wave_analyze`,
`wave_compare`, `wave_spectrum`, `wave_spectrogram`, `wave_response` and
`wave_harmonics`. For example, use the files from the listening test.

```json
{"name":"wave_compare","arguments":{"a":"out/dry.wav","b":"out/wet.wav","plot":true}}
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
- `fields` is a list of 1–24 dotted result paths. The response includes
  `ok` and the requested paths as literal keys. Array indexes are zero-based
  within the returned page. For example, `"dbfs.0.1"` picks the second bin
  in the first selected spectrogram window. Include `"selection"` for page
  metadata or `"plot"` for image dimensions when selecting fields.
- Compact reports use six significant digits. Explicit pages, `hz` and
  `fields` retain the CLI's full precision by default. Set `precision` from
  3 to 15 to round floating-point results to that many significant digits.
  Frame counts and integer indexes are unchanged.
- For more detail, request `dynamics.timeline` from analyze, `summary.peaks`
  from spectrum, `summary.slices` from spectrogram, or `summary.bookmarks`
  from response. Harmonics shows up to four rows per table, row counts
  and the strongest overtone. Request `harmonics` and `alias_candidates`
  for the complete tables. See [spectral changes](BANDS.md) for the B−A
  level, energy redistribution and timing conventions used by compare.

## Tool guide

All names start with `wave_`. Inputs use actual parameter units, Hz, seconds and zero-based offsets. Look up IDs, units, ranges and taps with `wave_inspect` first.

| Tool | Common arguments and results |
| --- | --- |
| `wave_capabilities` | No arguments. Returns the backend version, available tools, path rules and limits. |
| `wave_skill` | Read built-in help with `topic` set to `start`, `syntax`, `dsp`, `audio`, `ui` or `agent`. |
| `wave_check`, `wave_inspect` | Supply one of `path` or self-contained `source`. Check returns a summary. Inspect returns metadata or one optional `symbol` definition. |
| `wave_symbols`, `wave_graph` | Pass a plugin `path` for declarations or direct dependencies. Symbols accepts a name substring in `query`. |
| `wave_affected` | Give `path` and `symbol` for transitive dependents. Set `direct` to true for immediate users. |
| `wave_generate` | Write a new float stereo `out` from `signal`. Choose sine, impulse, sweep, noise, pink, square, two-tone, silence or demo. Set `seed` for repeatability. |
| `wave_render` | Give plugin `path`, a fresh `out` and either `input` WAV or `signal`. Use `set`, `tap`, `at`, `tail` and `block` for parameters, observations, automation, decay and callback size. |
| `wave_listen` | Give WAV `path` and optional `offset` and `seconds`. Returns audio and clip metadata. |
| `wave_analyze`, `wave_compare` | Measure one WAV `path` or compare reference `a` with candidate `b` of equal rate and length. |
| `wave_spectrum`, `wave_spectrogram` | Measure one WAV `path`. Set `fft` and `channel`. Spectrum reports the overall peak. Spectrogram accepts `hop` in samples. |
| `wave_response` | Measure a plugin `path` with an impulse. Optional `rate`, `fft`, `channel`, `amp` and `set`. Nonlinear effects depend on stimulus level. |
| `wave_harmonics` | Use a steady tone WAV `path` with known fundamental `freq` to estimate THD and THD+N. |
| `wave_bench` | Time native callbacks and compilation for `path`. Set `rate`, `block`, `iterations`, `set` and `automate`. Compare runs under matching conditions. |
| `wave_test` | Run built-in plugin checks for `path`, including the sibling `.test.json` suite when present. |

Generated sources default to two seconds at 48 kHz, 1 kHz oscillator frequency and 0.5 amplitude. A render without a source uses a sine. For a WAV input the default is the entire file at its own rate. Use `offset` and `seconds` to select an input region and omit `amp`, `freq` and `seed`. A timed change such as `"at":[{"seconds":0.25,"id":"trim","value":-12}]` applies relative to the start of the render. A positive `tail` appends silence before processing. Render returns compact metrics. To inspect the full dynamics timeline or choose specific measurements, run `wave_analyze` on the output file with `fields`.

## Reading results efficiently

- Each call returns compact JSON in `content[0].text`. Starting with `2025-06-18` the same object is available in `structuredContent`. Tool failures set `isError` and carry `error.code`, `error.message` and source positions when available. Unknown methods, unknown tools and malformed envelopes use JSON-RPC errors.
- Inspect, symbols, graph and affected accept `offset` and `limit` (48 by default, 128 maximum). Each paged list or mapping has `selection.<field>` with `offset`, `count`, `total` and `next`. A null `next` means the last page. Graph keys are sorted.
- For one frequency, pass `"hz":1000` to spectrum or response. The result contains scalar values for the nearest FFT bin and its actual frequency. For exact consecutive bins, omit `hz` and use `start_bin` and `max_bins` (8 by default, 128 maximum). Check `selection.bins.next` for the next starting bin.
- Spectrogram returns `dbfs[window][bin]`. Use `start_window` and `max_windows` (2 by default, 12 maximum) alongside the bin controls. The complete transform is limited to 262,144 cells before slicing. Errors suggest a larger hop.
- Undefined quantities can be null. See [ANALYSIS.md](ANALYSIS.md) for measurement conventions.

## Boundaries

The working directory is the workspace. Absolute and relative paths must resolve inside it, including symlinks. Inputs must be regular `.wave` or `.wav` files. Wave's compiler confines includes and views to the plugin folder. In-memory source has a 65,536-character limit and cannot reference external files. A sibling test suite must stay in the workspace and fit in 256 KiB.

Only generate and render publish workspace files. They create parent directories, validate the staged WAV and link it into place without overwriting existing files. The destination filesystem must support hard links. The adapter offers no raw argv, shell, editor script, package build or source mutation tool. Use a trusted launcher, compiler and private native cache. This is a local developer tool. The path checks assume another process is not swapping directories during a call.

- Native audio input is limited to 64 MiB and 5,760,000 frames. Generated durations and explicit render regions are limited to 30 seconds. Output including the tail is limited to 5,760,000 frames. Native rates span 8–192 kHz.
- Listening seeks directly to the requested region of a mono or stereo RIFF WAV. It accepts 8/16/24/32-bit PCM and float32, including extensible headers. The preview preserves channels and rate, uses PCM16 and defaults to one second. Requests can specify up to three seconds. The returned clip ends at 96,000 frames or EOF, whichever comes first. Check `truncated`, `clipped_samples` and `non_finite`. Over-range values saturate and non-finite values become silence.
- Benchmarks allow 10–100,000 iterations and up to 50 million measured frames. Wave runs one backend command at a time with at most eight outstanding calls. `notifications/cancelled` stops a pending or running command. Each process has a 60-second deadline and bounded stdout and stderr.
- A request line may contain up to 256 KiB. A result's JSON payload may contain up to 48 KiB. Audio or an optional PNG up to 4 MiB travels in a separate content block within the same response.

## Reproduce the tests

From the checkout root, run the isolated protocol tests with the system Python. These use a fixture CLI and temporary workspaces.

```sh
python3 -B -m unittest discover -s agents/tests -v
```

The optional [interoperability test](../agents/tests/interop.py) uses the official Python SDK. It validates tool schemas and returned content. With `--live` it runs a small native half-gain plugin through the real launcher and checks the measured peak, spectrum, impulse gain, decoded audio samples and callback report. It also verifies the CRCs, decodes the pixels of all six PNG reports, checks compact text sizes and tests exact field selection.

```sh
uv venv --python 3.12 .tools/agents/modern
uv pip install --python .tools/agents/modern/bin/python 'mcp==2.3.0'
.tools/agents/modern/bin/python -B agents/tests/interop.py
.tools/agents/modern/bin/python -B agents/tests/interop.py --live ./wave

uv venv --python 3.12 .tools/agents/client
uv pip install --python .tools/agents/client/bin/python 'mcp==1.30.0'
.tools/agents/client/bin/python -B agents/tests/interop.py --live ./wave
```

Skip environment creation and installation when those clients already exist. A built executable such as `target/release/wave` also works in place of `./wave`. The test runs in a temporary project, directs the native cache there and removes the workspace on exit.
