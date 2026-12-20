"""Typed, closed set of MUD operations. Tool schemas also drive validation."""

import json
import math
import re

import wav_clip
import mud_cli as cli


def number(description, low, high, default=None, kind="number"):
    spec = dict(type=kind, description=description, minimum=low, maximum=high)
    if default is not None:
        spec["default"] = default
    return spec


def integer(description, low, high, default=None):
    return number(description, low, high, default, "integer")


def string(description, **options):
    return dict(type="string", description=description, minLength=1, **options)


def obj(properties, required=()):
    return dict(type="object", properties=properties, required=list(required),
                additionalProperties=False)


SOURCE = string("A self-contained MUD plugin, without includes or external views.", maxLength=65536)
PLUGIN = string("Workspace .mud plugin path.", maxLength=4096, pattern=r"^.+\.[mM][uU][dD]$")
WAV = string("Workspace mono/stereo WAV path.", maxLength=4096, pattern=r"^.+\.[wW][aA][vV]$")
OUT = dict(WAV, description="New .wav path in the workspace. Existing files are preserved.")
IDENT = r"^[A-Za-z_][A-Za-z0-9_]{0,127}$"
SYMBOL = string("Symbol name from mud_symbols.", pattern=IDENT)
CHANNEL = string("Measured channel.", enum=["left", "right"], default="left")
HZ = number("Return scalars at the nearest bin in Hz instead of a page.", 0, 96000)
TIMES = dict(type="array", minItems=1, maxItems=64,
             items=number("Seconds from 0 up to but excluding the WAV duration.", 0, 720))
WINDOWS = dict(type="array", minItems=1, maxItems=16, description="Half-open [start,end] pairs in seconds.",
               items=dict(type="array", minItems=2, maxItems=2, items=number("Seconds.", 0, 720)))
BANDS = dict(type="array", minItems=1, maxItems=16, description="[low,high] Hz passbands. Same filter as focus.",
             items=dict(type="array", minItems=2, maxItems=2, items=number("Frequency in Hz.", 0, 96000)))
FREQUENCIES = dict(type="array", minItems=1, maxItems=64,
                   items=number("Frequency from DC through Nyquist in Hz.", 0, 96000))
BIN_DATA = ["array", "number", "null"]
MEASUREMENT = ["number", "null"]
VALUE = {"type": "number", "minimum": -3.4e38, "maximum": 3.4e38}
ASSIGNMENTS = dict(type="object", description="Parameter ID → value in declared units, e.g. {\"mix\":0.25}.",
                   propertyNames={"pattern": IDENT}, maxProperties=128,
                   additionalProperties=VALUE)
VARY = dict(ASSIGNMENTS, description="Parameter IDs and value lists. Tests every combination.",
            minProperties=1, maxProperties=8,
            additionalProperties=dict(type="array", items=VALUE, minItems=1, maxItems=128))
EVENTS = dict(type="array", maxItems=128, description="Timed parameter changes in rendered time.",
              items=obj(dict(seconds=number("Time from render start.", 0, 750),
                             id=string("Parameter ID or @bpm.", pattern=r"^(?:@bpm|[A-Za-z_][A-Za-z0-9_]{0,127})$"),
                             value=dict(VALUE, description="Value in declared units.")),
                        ["seconds", "id", "value"]))
RATE = integer("Sample rate in Hz.", 8000, 192000, 48000)
BLOCK = integer("Audio callback size in frames.", 1, 65536, 128)
BPM = number("Simulated host tempo in quarter notes per minute.", 1, 1000)
FFT = dict(type="integer", description="FFT length in samples, a power of two.",
           enum=[2 ** i for i in range(4, 19)])
STIMULUS = dict(
    signal=string("Test stimulus.", enum=["sine", "impulse", "noise", "stereo-noise", "sweep", "silence",
                                         "demo", "pink", "square", "two-tone"]),
    seconds=number("Duration in seconds.", 0.001, 30, 2),
    freq=number("Oscillator frequency in Hz, below Nyquist.", 0.001, 96000, 1000),
    amp=number("Linear amplitude. Values above 1 can clip playback.", 0, 16, 0.5),
    seed=integer("Seed for noise generation.", 0, 2**53 - 1, 1),
    rate=RATE,
)
PAGE = dict(offset=integer("First record, zero-based.", 0, 1_000_000, 0),
            limit=integer("Maximum records per list.", 1, 128, 48))
BINS = dict(start_bin=integer("First frequency bin, zero-based. DC is bin 0.", 0, 131072, 0),
            max_bins=integer("Maximum consecutive frequency bins to return.", 1, 128, 8))
SUMMARIES = {"probe", "sweep", "decay"}
LAB_TOOLS = {"analyze", "compare", "spectrum", "spectrogram", "response", "harmonics"} | SUMMARIES
LAB_OPTIONS = dict(
    plot=dict(type="boolean", default=False,
              description="Attach the meter as a PNG image. No workspace file is created."),
    fields=dict(type="array", minItems=1, maxItems=24,
                description='Exact result paths after paging, e.g. ["summary","dbfs.0"]. Use dots for nested fields.',
                items=string("One dotted result path.", maxLength=160,
                             pattern=r"^[A-Za-z_][A-Za-z0-9_]*(?:\.(?:[A-Za-z_][A-Za-z0-9_]*|[0-9]{1,6})){0,7}$")),
    precision=integer("Significant digits. Defaults to 6 for summaries, full precision for fields, hz and explicit pages.", 3, 15),
)

PREVIEW = string("Optional attachment. Audio is bounded PCM16. Plot is a single PNG.",
                 enum=["none", "audio", "plot"], default="none")
REGION = dict(offset=number("Start time within the input WAV in seconds.", 0, 720))
SETTINGS = dict(path=PLUGIN, block=BLOCK, set=ASSIGNMENTS, bpm=BPM)
GENERATED = dict(STIMULUS, seconds=number("Seconds. Defaults to 10 for demo, 2 for other generators or the full input.", 0.001, 30))
SOURCE_OPTIONS = dict(SETTINGS, input=WAV, tail=number("Append seconds of silence to capture decay.", 0, 30, 0))
PROCESS = dict(SOURCE_OPTIONS, at=EVENTS,
               trim_tail=number("Trim the tail to the last loud sample plus 250 ms. Requires tail > 0. dBFS.", -160, 0),
               tap=string("Use this observation instead of the main output.", pattern=IDENT),
               **REGION, **STIMULUS)
DETAIL = dict(fields=LAB_OPTIONS["fields"], precision=LAB_OPTIONS["precision"], preview=PREVIEW)
TOOLS = {}


def tool(command, title, description, fields, required=(), outputs=None):
    name = "mud_" + command
    read_only = command not in ("render", "generate", "audition", "focus", "test")
    if command in LAB_TOOLS:
        fields = dict(fields, **LAB_OPTIONS)
        outputs = dict(outputs or {}, plot="object")
    schema = obj(fields, required)
    if command in ("check", "inspect"):
        schema["oneOf"] = [{"required": ["path"]}, {"required": ["source"]}]
    if command in ("render", "audition", "sweep"):
        schema["not"] = {"required": ["input", "signal"]}
    if command in ("render", "audition"):
        schema["dependentRequired"] = {"trim_tail": ["tail"]}
    if command == "spectrogram":
        schema["dependentRequired"] = {"at": ["hz"], "hz": ["at"]}
    result = {"ok": {"type": "boolean"}, "error": {"type": "object"}}
    for key, kind in (outputs or {}).items():
        result[key] = {"type": kind}
    TOOLS[name] = dict(name=name, title=title, description=description, inputSchema=schema,
                       outputSchema=dict(type="object", properties=result, required=["ok"]),
                       annotations=dict(readOnlyHint=read_only, destructiveHint=False,
                                        idempotentHint=read_only, openWorldHint=False))


tool("capabilities", "Discover MUD", "Query the installed MUD CLI, available tools and local resource limits.",
     {}, outputs=dict(cli="object", limits="object", tools="array"))
tool("skill", "Read the MUD reference", "Get built-in examples, language syntax and DSP or tooling conventions.",
     dict(topic=string("Topic or API name, e.g. dsp, MUD.onSpectrum, presets. List with topics.",
                       pattern=r"^[A-Za-z0-9][A-Za-z0-9_ .-]{0,95}$", default="start")))
tool("describe", "Explain a MUD command", "Get examples and measurement conventions for one CLI command. This only returns help. Use tools/list for MCP-specific inputs.",
     dict(command=string("CLI command, e.g. spectrum or audition.", pattern=r"^[a-z][a-z0-9-]{0,63}$"),
          details=dict(type="boolean", default=False, description="Include CLI arguments and defaults.")),
     ["command"], dict(command="string", text="string", arguments="array"))
tool("check", "Check a plugin", "Type-check a file or in-memory MUD source. Supply exactly one. Errors include source locations.",
     dict(path=PLUGIN, source=SOURCE),
     outputs=dict(name="string", latency_samples="integer", params="integer", observations="array", symbols="integer"))
tool("inspect", "Inspect a plugin", "Get parameter IDs, ranges, units, observation taps and symbols. Supply exactly one of path or source.",
     dict(path=PLUGIN, source=SOURCE, symbol=dict(SYMBOL, description="Inspect just this definition."), **PAGE),
     outputs=dict(name="string", latency_samples="integer", params="array", observations="array", symbols="array"))
tool("symbols", "List symbols", "Locate declarations, types and direct dependencies in a plugin.",
     dict(path=PLUGIN, query=string("Filter by name substring.", pattern=r"^[A-Za-z0-9_]{1,128}$"), **PAGE),
     ["path"], dict(symbols="array"))
tool("graph", "Trace dependencies", "Read a plugin's dependency graph. Use mud_affected for a single change.",
     dict(path=PLUGIN, **PAGE), ["path"], dict(dependencies="object"))
tool("affected", "Find affected symbols", "Find downstream symbols affected by changing a named symbol.",
     dict(path=PLUGIN, symbol=SYMBOL, direct=dict(type="boolean", description="Only direct users.", default=False), **PAGE),
     ["path", "symbol"], dict(dependents="array", direct="boolean"))
tool("generate", "Generate test audio", "Write a reproducible stereo float WAV. Audition it with mud_listen.",
     dict(out=OUT, **STIMULUS), ["signal", "out"], dict(output="string", frames="integer", rate="integer"))
tool("render", "Render a plugin", "Run a plugin on a signal (default sine) or input WAV (whole file by default, omit amp/freq/seed). Use mud_inspect for IDs and taps.",
     dict(out=OUT, align=dict(type="boolean", default=False, description="Compensate processor latency."),
          **PROCESS), ["path", "out"],
     dict(output="string", frames="integer", rate="integer", block="integer", faults="integer",
          aligned="boolean", latency_samples="integer", metrics="object", tail="object"))
tool("audition", "Compare a plugin with dry audio", "Render with latency compensation and compare. Defaults to a ten-second demo. Preview audio for a dry/matched A/B or plot for the change chart. Temporary unless out names a new directory.",
     dict(PROCESS, seconds=GENERATED["seconds"],
          out=string("Optional new workspace directory for the complete audition bundle.", maxLength=4096),
          **DETAIL), ["path"],
     dict(name="string", frames="integer", rate="integer", aligned="boolean", latency_samples="integer",
          faults="integer", tail="object", compare="object", clip="object", dir="string", files="array",
          audio="object", plot="object"))
tool("focus", "Isolate a band or time region", "Measure an excerpt with a tapered stereo bandpass. Preview audio or the spectrum overlay. Temporary unless out names a new WAV.",
     dict(path=WAV, out=OUT, low=number("Lower passband edge in Hz.", 0, 96000, 0),
          high=number("Upper passband edge in Hz, defaults to Nyquist.", 0, 96000),
          fft=dict(FFT, default=4096), seconds=number("Duration in seconds. Defaults to the remaining input.", 0.001, 30),
          **REGION, **DETAIL), ["path"],
     dict(output="string", frames="integer", sample_rate="integer", energy_share=MEASUREMENT,
          source_peak_s=MEASUREMENT, audio="object", plot="object"))
tool("listen", "Listen to a short clip", "Return a PCM16 audio/wav block at original rate and channel count. Limited to 3 s and 96000 frames. No playback or file writes.",
     dict(path=WAV, offset=number("Start time in seconds.", 0, 1_000_000, 0),
          seconds=number("Requested preview duration in seconds.", 0.001, wav_clip.MAX_CLIP_SECONDS, 1)),
     ["path"], dict(rate="integer", channels="integer", frames="integer", truncated="boolean"))
tool("analyze", "Measure a WAV", "Measure levels and stereo balance. Supply at for local points or request fields such as history.rows.0.",
     dict(path=WAV, at=TIMES), ["path"], dict(peak="number", rms="number", lufs=MEASUREMENT,
          true_peak_dbtp=MEASUREMENT, correlation=MEASUREMENT, dynamics="object", history="object", points="array"))
tool("compare", "Compare two WAVs", "Compare equal-length WAVs at one rate. Get B−A levels, timing and tonal shifts. Request spectral_change.bands or changes.timeline for detail.",
     dict(a=dict(WAV, description="Reference WAV."), b=dict(WAV, description="Candidate WAV."),
          hz=FREQUENCIES, window=WINDOWS, bands=BANDS, fft=FFT),
     ["a", "b"],
     dict(difference_rms="number", difference_dbfs=MEASUREMENT, correlation=MEASUREMENT, match_gain_db=MEASUREMENT,
          changes="object", spectral_change="object", detail="object", points="array", windows="array", bands="array"))
tool("spectrum", "Measure a spectrum", "Average and maximum hold per bin. Set hz for a frequency, against for a reference, channel=stereo for R−L phase, coherence and mono loss.",
     dict(path=WAV, against=dict(WAV, description="Reference WAV at the same rate."),
          fft=dict(FFT, default=4096), channel=dict(CHANNEL, enum=["left", "right", "stereo"]), hz=HZ, **BINS),
     ["path"], dict(hz=BIN_DATA, dbfs=BIN_DATA, hold_dbfs=BIN_DATA, reference="object", summary="object", stereo="object",
                   mono_loss_db=BIN_DATA, coherence=BIN_DATA, rl_phase_deg=BIN_DATA))
tool("spectrogram", "Measure a spectrogram", "Plots use multiple resolutions unless fft or hop is explicit. Get a dBFS page [window][bin], or supply at and hz for up to 64 time × frequency points. Check covered for gaps.",
     dict(path=WAV, channel=dict(CHANNEL, enum=["left", "right", "stereo"]), fft=FFT, at=TIMES, hz=FREQUENCIES,
          hop=integer("Complete windows starting at zero. Omit for automatic edge coverage.", 1, cli.MAX_FRAMES),
          start_window=integer("First time window, zero-based.", 0, cli.MAX_CELLS, 0),
          max_windows=integer("Maximum time windows to return.", 1, 12, 2), **BINS),
     ["path"], dict(dbfs="array", summary="object", points="array"))
tool("response", "Measure impulse response", "Measure magnitude, phase and group delay. Request summary.bookmarks for a frequency overview.",
     dict(path=PLUGIN, rate=RATE, fft=dict(FFT, default=8192), channel=CHANNEL, hz=HZ,
          amp=number("Impulse amplitude, compensated in reported response.", 0.000001, 16, 1),
          set=ASSIGNMENTS, **BINS), ["path"],
     dict(hz=BIN_DATA, magnitude_db=BIN_DATA, phase_deg=BIN_DATA, group_delay_samples=BIN_DATA,
          summary="object", time="object"))
tool("harmonics", "Measure distortion", "Fit THD and THD+N for a steady sine. Request harmonics or alias_candidates in fields for all fitted rows.",
     dict(path=WAV, channel=CHANNEL, freq=number("Fundamental in Hz, below Nyquist.", 0.001, 96000, 1000)),
     ["path"], dict(thd="number", harmonics="array"))
tool("probe", "Probe a plugin", "Measure stereo gain and phase by tone and level. Isolated tones include distortion. Use fields like rows.0.left.gain_db for exact values.",
     dict(SETTINGS, vary=VARY, rate=RATE, rates=dict(type="array",minItems=1,maxItems=16,
          items={k:v for k,v in RATE.items() if k!="default"}), window=WINDOWS, seconds=number("Measurement duration in seconds.", 0.001, 30, 0.25),
          warmup=number("Settling time before measurement in seconds.", 0, 30, 0.25),
          hz=dict(type="array", minItems=1, maxItems=64,
                  items=number("Frequency above DC and below Nyquist.", 0.001, 96000)),
          db=dict(type="array", minItems=1, maxItems=64, default=[-12],
                  items=number("Peak dBFS per tone.", -140, 12)),
          together=dict(type="boolean", default=False, description="Play and fit all tones together.")),
     ["path"], dict(count="integer", rows="array", table="array", runs="integer", faults="integer"))
tool("sweep", "Sweep parameter combinations", "Compare peak, loudness and stereo ranges on a shared input or demo. Request rows via fields.",
     dict(SOURCE_OPTIONS, vary=VARY, **GENERATED), ["path", "vary"],
     dict(count="integer", clipped_settings="integer", ranges="object", rows="array", faults="integer"))
tool("decay", "Measure a captured tail", "Locate echoes and stereo energy decay in a WAV. Request events or crossings via fields.",
     dict(path=WAV, period_ms=number("Analyze intervals of this length in ms.",0.005,720000),
          start_ms=number("Start of the first period in ms.",0,720000)), ["path"],
     dict(event_count="integer", decay_ms="object", warnings="array", periods="array",
          period_count="integer",table="array"))
tool("bench", "Benchmark callbacks", "Measure native callback timing and deadline misses. Use a quiet machine and compare identical settings.",
     dict(path=PLUGIN, rate=RATE, block=BLOCK, set=ASSIGNMENTS,
          automate=dict(type="boolean", description="Alternate parameter targets each block.", default=False),
          iterations=integer("Measured callback count.", 10, 100000, 20000)), ["path"],
     dict(callback_ns="object", compile_ns="object", deadline_misses="integer",
          mean_budget_pct="number", p999_budget_pct="number", max_budget_pct="number"))
tool("test", "Test a plugin", "Run built-in checks and the plugin's sibling .test.json suite, if present.",
     dict(path=PLUGIN, case=string("Run only this exact .test.json case name.",maxLength=512),
          replay=string("Run only one stress.case, e.g. 48000/31 or 48000/31/stereo.", pattern=r"^[0-9]{5,6}/[0-9]{2,4}(/stereo)?$"),
          out=OUT, fields=LAB_OPTIONS["fields"]), ["path"],
     dict(checks="integer", faults="integer", cases="array", stress="object", output="string"))


# Keep the same input constraints in both profiles. Leave field-by-field prose,
# titles and detailed output schemas to the opt-in catalog.
DEFAULT = {
    "inspect": "Controls or one symbol from a .mud path or inline source.",
    "audition": "Matched A/B audio or plot for demo, signal or WAV. Set out to save.",
    "probe": "Gain, phase, distortion. db per tone. together fits chords. vary sweeps controls. rates replaces rate. window is [[start,end],...] in seconds instead of warmup/seconds.",
    "listen": "WAV excerpt in seconds, up to 3 s or 96000 frames.",
    "test": "Stress and .test.json. Choose case by name or replay by stress ID. out saves that WAV or worst stress run.",
    "skill": "One MUD guide topic.",
}


def tools_for(all_tools):
    if all_tools:
        return TOOLS

    def concise(spec):
        if not isinstance(spec, dict):
            return spec
        result = {k: concise(v) for k, v in spec.items() if k != "description"}
        if result.get("required") == []:
            del result["required"]
        # Keep every constraint. A mandatory pattern can already disallow
        # the empty string, e.g. a path ending in .mud or a control ID.
        if result.get("minLength") == 1 and "pattern" in result and not re.search(result["pattern"], ""):
            del result["minLength"]
        return result

    result = {}
    for command, description in DEFAULT.items():
        name = "mud_" + command
        spec = TOOLS[name]
        result[name] = dict(name=name, description=description, annotations=spec["annotations"],
                            inputSchema=concise(spec["inputSchema"]))
    return result


def validate(value, spec, label="arguments"):
    """Validate the subset of JSON Schema used above, then apply field defaults."""
    kind = spec["type"]
    if kind == "boolean":
        if type(value) is not bool:
            raise ValueError(f"Expected a boolean for {label}")
        return value
    if kind == "array":
        low = spec.get("minItems", 0)
        if not isinstance(value, list) or not low <= len(value) <= spec["maxItems"]:
            raise ValueError(f"Expected a list of {low}..{spec['maxItems']} entries for {label}")
        return [validate(item, spec["items"], f"{label}[{i}]") for i, item in enumerate(value)]
    if kind == "object":
        if not isinstance(value, dict) or not spec.get("minProperties", 0) <= len(value) <= spec.get("maxProperties", 256):
            raise ValueError(f"Expected a bounded object for {label}")
        missing = set(spec.get("required", [])) - value.keys()
        if missing:
            raise ValueError(f"Missing {', '.join(sorted(missing))}")
        if "oneOf" in spec and sum(k in value for k in ("path", "source")) != 1:
            raise ValueError("Supply exactly one of path or source")
        if "not" in spec and set(spec["not"]["required"]) <= value.keys():
            raise ValueError("Supply input or signal, not both")
        props = spec.get("properties", {})
        result = {k: v["default"] for k, v in props.items() if "default" in v}
        for key, item in value.items():
            field = props.get(key, spec["additionalProperties"])
            if not field or "propertyNames" in spec and not re.fullmatch(spec["propertyNames"]["pattern"], key):
                raise ValueError(f"Unexpected {label} key {key[:128]!r}")
            result[key] = validate(item, field, key)
        return result
    if kind == "string":
        if not isinstance(value, str) or not 1 <= len(value) <= spec.get("maxLength", 4096):
            raise ValueError(f"Expected a nonempty string for {label} within the length limit")
        if "\0" in value or ("pattern" in spec and not re.fullmatch(spec["pattern"], value)):
            raise ValueError(f"Invalid {label}. {spec['description']}")
        value.encode("utf-8")
    else:
        if type(value) not in (float, int) or not math.isfinite(value):
            raise ValueError(f"Expected a finite number for {label}")
        if kind == "integer":
            if int(value) != value:
                raise ValueError(f"Expected an integer for {label}")
            value = int(value)
        if "minimum" in spec and not spec["minimum"] <= value <= spec["maximum"]:
            raise ValueError(f"{label} must be in {spec['minimum']}..{spec['maximum']}")
        # A JSON -0.0 denotes the origin for time and frequency axes. Avoid
        # passing a leading hyphen to the CLI for unsigned numeric options.
        if value == 0 and spec.get("minimum") == 0:
            value = 0
    if "enum" in spec and value not in spec["enum"]:
        raise ValueError(f"Invalid {label}. Choose one of {spec['enum']}")
    return value


def page(total, start, limit):
    if start > total:
        raise ValueError(f"Offset {start} is past the end of {total} entries")
    end = min(total, start + limit)
    return slice(start, end), dict(offset=start, count=end-start, total=total,
                                   next=end if end < total else None)


def select(command, data, args):
    """Keep arrays aligned. Offsets refer to exact bins or records, never resampled data."""
    if command in ("response", "spectrum") and "hz" not in args:
        total = len(data["hz"])
        bins, info = page(total, args["start_bin"], args["max_bins"])
        # The overlay is another complete spectrum, with its own peak hold.
        # A single page applies to both tracks before resolving field paths.
        for track in (data, data.get("reference", {})):
            for key, value in track.items():
                if isinstance(value, list) and len(value) == total:
                    track[key] = value[bins]
        data["selection"] = {"bins": info}
    elif "limit" in args:
        selection = {}
        for key, value in data.items():
            if key == "dependencies" and isinstance(value, dict):
                records, info = page(len(value), min(args["offset"], len(value)), args["limit"])
                data[key] = {k: value[k] for k in sorted(value)[records]}
                selection[key] = info
            elif isinstance(value, list):
                offset = min(args["offset"], len(value))
                records, info = page(len(value), offset, args["limit"])
                data[key] = value[records]
                selection[key] = info
        if selection:
            data["selection"] = selection
    return data


def requested_fields(data, fields):
    # Resolve paths on the already aligned page. Retain CLI dotted keys so an
    # individual list item can be requested without constructing a sparse list.
    selected = {"ok": True}
    for key in fields:
        if key in data:  # Native --fields returns dotted keys directly.
            selected[key] = data[key]
            continue
        item = data
        for part in key.split("."):
            if isinstance(item, list) and part.isdigit() and int(part) < len(item):
                item = item[int(part)]
            elif isinstance(item, dict) and part in item:
                item = item[part]
            else:
                raise ValueError(f"Unknown field on this page: {key}")
        selected[key] = item
    return selected


def compact(command, data, fields=None):
    """Keep useful landmarks while making complete branches available via fields."""
    if command == "spectrum" and "peaks" in data.get("summary", {}):
        summary = data["summary"]
        summary["peak_count"] = len(summary["peaks"])
        if not fields:
            summary["peaks"] = summary["peaks"][:3]
    if command == "harmonics":
        for key in ("harmonics", "alias_candidates"):
            if key in data:
                rows = data[key]
                data[key + "_count"] = len(rows)
                if key == "harmonics":
                    measured = (r for r in rows if r["order"] > 1 and r["dbc"] is not None)
                    data["strongest_harmonic"] = max(measured, key=lambda r: r["dbc"], default=None)
                if not fields:
                    data[key] = rows[:4]
    if fields:
        return requested_fields(data, fields)

    def keep(key, names):
        if isinstance(data.get(key), dict):
            data[key] = {k: data[key][k] for k in names.split() if k in data[key]}

    if command == "spectrum" and "reference" in data:
        keep("reference", "source frames_used windows hz dbfs hold_dbfs peak_hz peak_dbfs")
    elif command == "audition":
        comparison = data["compare"]
        for side in ("a", "b"):
            row = comparison[side]
            comparison[side] = {k: row[k] for k in ("peak_dbfs", "rms_dbfs", "lufs", "true_peak_dbtp")}
            comparison[side]["warnings"] = row["dynamics"]["warnings"]
        comparison["changes"] = {"worst_residual": comparison["changes"]["worst_residual"]}
        shifts = comparison["spectral_change"]
        comparison["spectral_change"] = {k: shifts[k] for k in ("rms_delta_db", "largest_shift")}
        keep("compare", "a b correlation difference_dbfs match_gain_db match_method "
                        "matched_difference_dbfs changes spectral_change")
        keep("spectrum", "centroid_hz rolloff_95_hz")
        for key in ("spectrogram", "kernel_hash", "source", "cache_hit", "native_load_ms"):
            data.pop(key, None)
    elif command == "analyze":
        keep("history", "step_frames step_s count loudest_momentary")
        keep("dynamics", "warnings onset_s active_end_s trailing_quiet_s balance_db mono_loss_db "
                         "mono_null loudest first_clip")
    elif command == "compare":
        # Dense stereo vectors remain available via fields. Requested
        # frequencies are already aligned and labeled by MUD in points.
        keep("detail", "bins bin_hz peak gain loss")
        for side in ("a", "b"):
            keep(side, "peak_dbfs rms_dbfs lufs true_peak_dbtp clipped_samples correlation")
        keep("changes", "typical_level_db gained_audio_s lost_audio_s level_spread_db worst_level worst_residual")
        keep("spectral_change", "rms_delta_db balance_delta_db largest_shift redistributed_fraction "
                                "bin_redistributed_fraction lag short_clip")
    elif command == "response":
        keep("summary", "silent capture_ms minimum maximum null_count warnings")
    elif command == "spectrogram":
        keep("summary", "silent silent_windows loudest brightest largest_change")
    return data


def round_values(item, precision):
    if isinstance(item, float):
        return float(format(item, f".{precision}g"))
    if isinstance(item, dict):
        return {key: round_values(x, precision) for key, x in item.items()}
    if isinstance(item, list):
        return [round_values(x, precision) for x in item]
    return item


def measurement(command, data, args, supplied):
    data = compact(command, data, args.get("fields"))
    # A single queried frequency or a deliberately requested page can be used
    # for numerical comparisons without losing precision to the default summary.
    explicit = {"fields", "hz", "start_bin", "max_bins", "start_window", "max_windows"}
    digits = args.get("precision", None if explicit.intersection(supplied) or "points" in data else 6)
    return round_values(data, digits) if digits else data


def render_source(args, supplied, demo=False):
    if "input" in args:
        if any(k in supplied for k in ("freq", "amp", "seed")):
            raise ValueError("Omit freq, amp and seed when rendering a WAV input")
        for key in ("seconds", "freq", "amp", "rate", "seed"):
            if key not in supplied:
                args.pop(key, None)
        path, fmt = cli.audio_input(args["input"])
        rate = fmt.rate
        frames = fmt.frames - wav_clip.frames(args.get("offset", 0), rate)
        if "seconds" in args:
            frames = min(frames, wav_clip.frames(args["seconds"], rate))
        flags = ["--input", path]
        if "offset" in args:
            flags.extend(["--offset", str(args["offset"])])
    else:
        if "offset" in args:
            raise ValueError("offset requires a WAV input")
        rate = args["rate"]
        signal = args.get("signal", "demo" if demo else "sine")
        args.setdefault("seconds", 10 if demo and signal == "demo" else 2)
        frames = wav_clip.frames(args["seconds"], rate)
        flags = ["--signal", signal]
    if args.get("align"):
        flags.append("--align")
    if frames + wav_clip.frames(args["tail"], rate) > cli.MAX_FRAMES:
        raise ValueError(f"Render including tail exceeds {cli.MAX_FRAMES} frames")
    for event in args.get("at", []):
        if event["id"] == "@bpm":
            validate(event["value"], BPM, "tempo")
        flags.extend(["--at", "{seconds}:{id}={value}".format(**event)])
    return flags


def regions(args, supplied, fmt=None):
    if "window" not in args:
        return []
    if {"warmup", "seconds"}.intersection(supplied):
        raise ValueError("Use window or warmup/seconds")
    args.pop("warmup", None)
    args.pop("seconds", None)
    for a, b in args["window"]:
        if a >= b or fmt and wav_clip.frames(b, fmt.rate) > fmt.frames:
            raise ValueError("Expected [start,end] within the file with start < end")
    return ["--window", ",".join(f"{a}..{b}" for a,b in args["window"])]


def experiment(args):
    """Map typed grids to bounded argv. MUD does parameter validation and DSP."""
    varied = args.get("vary", {})
    if set(varied).intersection(args.get("set", {})):
        raise ValueError("Use one of set or vary for a given parameter")
    count = math.prod(len(values) for values in varied.values())
    flags = []
    if "db" in args:
        rates = args.get("rates", [args["rate"]])
        if len(set(rates)) != len(rates):
            raise ValueError("Choose unique rates")
        if any(hz >= min(rates) / 2 for hz in args.get("hz", ())):
            raise ValueError("All tones must be below Nyquist")
        # Without an explicit tone list, MUD selects reference tones below
        # Nyquist and checks the total grid size after that selection.
        count *= len(args["db"]) * (len(args["hz"]) if "hz" in args else 1)
        count *= len(rates) * len(args.get("window", [None]))
        end = (max(b for _, b in args["window"]) if "window" in args else args["seconds"] + args["warmup"])
        if wav_clip.frames(end, max(rates)) > cli.MAX_FRAMES:
            raise ValueError("Reduce measurement or warmup duration")
        if "rates" in args:
            args["rate"] = rates
        if args["together"]:
            flags.append("--together")
    if count > 1024:
        raise ValueError("Use up to 1024 measurements")
    for name, values in varied.items():
        flags.extend(["--vary", name + "=" + ",".join(map(str, values))])
    return flags


def time_query(command, args, supplied, fmt):
    """Project time lookups in MUD so dense matrices and history rows stay local."""
    flags = []
    if command == "spectrogram":
        if ("at" in args) != ("hz" in args):
            raise ValueError("Use at and hz together for spectrogram points")
        if "at" in args:
            if {"start_window", "max_windows", "start_bin", "max_bins"}.intersection(supplied):
                raise ValueError("Use either point queries or page controls")
            if len(args["at"]) * len(args["hz"]) > 64:
                raise ValueError("Use at most 64 time × frequency pairs")
            if any(hz > fmt.rate / 2 for hz in args["hz"]):
                raise ValueError("Frequencies must be between DC and Nyquist")
            if any(k.split(".")[0] in ("dbfs", "selection") for k in args.get("fields", ())):
                raise ValueError("For the dbfs matrix or selection, omit at and hz")
        else:
            # Only the analyzer selects the STFT grid. Page offsets apply
            # before transport so the CLI never returns a full matrix.
            page_keys = ("start_window", "start_bin", "max_windows", "max_bins")
            return ["--page", ",".join(str(args[k]) for k in page_keys)] + projection(args)
    if "at" in args:
        if any(t >= fmt.frames / fmt.rate for t in args["at"]):
            raise ValueError("Times must fall before the end of the WAV")
        flags.extend(["--at", ",".join(map(str, args["at"]))])
        if "fields" not in args:
            args["fields"] = ["points"]
            if command == "spectrogram":
                args["fields"].extend(["hop", "gap_frames", "unused_tail_frames", "auto_hop", "first_center_s"])
            if args["plot"]:
                args["fields"].append("plot")
    return flags + projection(args)


def projection(args):
    flags = []
    if "fields" in args:
        # MUD writes a filename. The adapter replaces it with image metadata.
        fields = [k for k in args["fields"] if k.split(".")[0] != "plot"]
        if args["plot"]:
            fields.append("plot")
        if not fields:
            raise ValueError("Request plot=true for image metadata")
        flags.extend(["--fields", ",".join(fields)])
    return flags


def execute(name, arguments, cancelled, *, brief=False):
    args = validate(arguments, TOOLS[name]["inputSchema"])
    command = name.removeprefix("mud_")
    if command == "capabilities":
        backend = cli.run(["serve"], cancelled, ("capabilities", {}))
        limits = dict(listen_seconds=wav_clip.MAX_CLIP_SECONDS, listen_frames=wav_clip.MAX_CLIP_FRAMES,
                      input_frames=cli.MAX_FRAMES, spectrogram_cells=cli.MAX_CELLS,
                      timeout_seconds=cli.TIMEOUT, plot_bytes=cli.MAX_PNG_BYTES)
        return dict(ok=True, cli=backend, tools=list(TOOLS), limits=limits,
                    paths="Workspace only. New WAV files or a new audition directory. Omit out for temporary focus and audition."), None
    if command == "listen":
        path = cli.input_file(args["path"], ".wav")
        return wav_clip.listen(path, args["offset"], args["seconds"])
    brief_inspect = brief and command == "inspect" and not {"offset", "limit"}.intersection(arguments)
    if "source" in args:
        params = {k: args[k] for k in ("source", "symbol") if k in args}
        data = cli.run(["serve"], cancelled, (command, params), summary=brief_inspect)
        return (data if brief_inspect else select(command, data, args)), None

    if command in ("spectrum", "response") and "hz" in args and ("start_bin" in arguments or "max_bins" in arguments):
        raise ValueError("Use hz for one frequency, or start_bin and max_bins for a page")
    argv = [command]
    if command == "describe":
        data = cli.run(["describe", args["command"]], cancelled)
        if not args["details"]:
            data.pop("arguments", None)
        return data, None
    if command == "skill":
        argv.append(args["topic"])
    elif command == "generate":
        argv.append(args["signal"])
    elif command == "compare":
        for key in ("a", "b"):
            path, fmt = cli.audio_input(args[key])
            if any(hz > fmt.rate / 2 for hz in args.get("hz", ())):
                raise ValueError("Comparison frequencies must be between DC and Nyquist")
            argv.append(path)
        argv.extend(regions(args, arguments, fmt))
        if "bands" in args:
            if any(low >= high or high > fmt.rate / 2 for low, high in args["bands"]):
                raise ValueError("Expected 0 <= low < high <= Nyquist in Hz")
            argv.extend(["--bands", ",".join(f"{low}..{high}" for low, high in args["bands"])])
        elif "fft" in args:
            raise ValueError("Comparison FFT requires bands")
    elif command in ("analyze", "harmonics", "spectrum", "spectrogram", "focus", "decay"):
        path, fmt = cli.audio_input(args["path"])
        argv.append(path)
        if "against" in args:
            reference, ref_fmt = cli.audio_input(args["against"])
            if fmt.rate != ref_fmt.rate:
                raise ValueError("Reference must have the same sample rate")
            argv.extend(["--against", reference])
        if command == "decay":
            if "start_ms" in args and "period_ms" not in args:
                raise ValueError("start_ms requires period_ms")
            for key in ("period_ms","start_ms"):
                if key in args:
                    argv.extend(["--"+key.replace("_","-"),str(args[key])])
        if command == "focus":
            if not args["low"] < args.get("high", fmt.rate / 2) <= fmt.rate / 2:
                raise ValueError("Use 0 <= low < high <= Nyquist")
            if wav_clip.frames(args.get("offset", 0), fmt.rate) >= fmt.frames:
                raise ValueError("offset exceeds input duration")
            if "offset" in args:
                argv.extend(["--offset", str(args["offset"])])
        if command in ("analyze", "spectrogram"):
            argv.extend(time_query(command, args, arguments, fmt))
    else:
        path = cli.input_file(args["path"], ".mud")
        argv.append(path)
        if command == "test" and "case" in args:
            if "replay" in args:
                raise ValueError("Use case or replay")
            argv.append("--case="+args["case"])
        if command == "test" and "replay" not in args:
            # MUD automatically reads a sibling suite, even without --suite.
            suite = cli.local(path.with_suffix(".test.json"))
            if suite.exists() and (not suite.is_file() or suite.stat().st_size > 256 * 1024):
                raise ValueError("Expected a regular .test.json suite up to 256 KiB")
        if "symbol" in args:
            argv.append(args["symbol"])
        if args.get("direct"):
            argv[0] = "references"
        if args.get("automate"):
            argv.append("--automate")
        if command == "bench" and args["iterations"] * args["block"] > 50_000_000:
            raise ValueError("Benchmark exceeds 50 million frames. Reduce block or iterations.")
        if command in ("render", "audition", "sweep"):
            argv.extend(render_source(args, arguments, command != "render"))
        if command == "probe":
            if {"rates", "rate"}.issubset(arguments):
                raise ValueError("Use rate or rates")
            argv.extend(regions(args, arguments))
        if command in ("probe", "sweep"):
            argv.extend(experiment(args))

    if command in ("compare", "probe", "sweep", "decay"):
        argv.extend(projection(args))
    if command == "test" and "fields" in args and "out" not in args:
        argv.extend(["--fields", ",".join(args["fields"])])
    if "trim_tail" in args:
        if args.get("tail", 0) <= 0:
            raise ValueError("trim_tail needs a positive tail in seconds")
        argv.extend(["--trim-tail", str(args["trim_tail"])])
    # Never forward arbitrary flags or allow callers to name an executable.
    for key in ("rate", "seconds", "freq", "amp", "seed", "block", "fft", "hop", "iterations",
                "tap", "tail", "channel", "hz", "query", "low", "high", "bpm", "db", "warmup", "replay"):
        if key in args:
            value = args[key]
            argv.extend(["--" + key, ",".join(map(str, value)) if isinstance(value, list) else str(value)])
    for key, value in args.get("set", {}).items():
        argv.extend(["--set", f"{key}={value}"])
    if command in ("render", "generate", "focus", "audition") or command == "test" and "out" in args:
        with cli.staged(argv, args.get("out"), args.get("preview"), cancelled) as (data, media):
            if command == "test" and "fields" in args:
                data = requested_fields(data, args["fields"])
            elif command in ("focus", "audition"):
                data = measurement(command, data, args, arguments)
            elif isinstance(data.get("metrics"), dict):
                data["metrics"] = round_values(compact("analyze", data["metrics"]), 6)
            # A request that cannot return its selected fields must not publish files.
            if len(json.dumps(data, allow_nan=False, separators=(",", ":"))) > cli.MAX_TEXT:
                raise cli.ToolError("LIMIT", "Result exceeds 48 KiB. Request fewer fields.")
            return data, media
    # Let the native CLI shape the common case. Exact field requests use
    # full rows before selecting, including measurements beyond a short table.
    local_compare = command == "compare" and ("window" in args or "bands" in args)
    summary = ((command in SUMMARIES or local_compare) and not {"fields", "precision"}.intersection(arguments)
               or brief_inspect or command == "test" and "fields" not in args)
    brief_levels = command == "analyze" and not {"fields", "precision"}.intersection(args)
    if args.get("plot"):
        data, media = cli.plotted(argv, cancelled, summary=summary or brief_levels)
    else:
        data, media = cli.run(argv, cancelled, summary=summary or brief_levels), None
    if summary:
        if data.get("truncated") and (command in SUMMARIES or local_compare):
            data["hint"] = "Use fields for exact values or full rows."
        return data, media
    if "against" in args:
        data["reference"]["source"] = str(reference.relative_to(cli.ROOT))
    data = select(command, data, args)
    if command in LAB_TOOLS:
        data = measurement(command, data, args, arguments)
    return data, media
