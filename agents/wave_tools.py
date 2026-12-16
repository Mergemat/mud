"""Typed, closed set of Wave operations. Tool schemas also drive validation."""

import math
import re

import wav_clip
import wave_cli as cli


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


SOURCE = string("A self-contained Wave plugin, without includes or external views.", maxLength=65536)
PLUGIN = string("Workspace .wave plugin path.", maxLength=4096, pattern=r"^.+\.[wW][aA][vV][eE]$")
WAV = string("Workspace mono/stereo WAV path.", maxLength=4096, pattern=r"^.+\.[wW][aA][vV]$")
OUT = dict(WAV, description="New .wav path in the workspace. Existing files are preserved.")
IDENT = r"^[A-Za-z_][A-Za-z0-9_]{0,127}$"
SYMBOL = string("Symbol name from wave_symbols.", pattern=IDENT)
CHANNEL = string("Measured channel.", enum=["left", "right"], default="left")
HZ = number("Return scalars at the nearest bin in Hz instead of a page.", 0, 96000)
BIN_DATA = ["array", "number", "null"]
MEASUREMENT = ["number", "null"]
VALUE = {"type": "number", "minimum": -3.4e38, "maximum": 3.4e38}
ASSIGNMENTS = dict(type="object", description="Parameter ID → value in declared units, e.g. {\"mix\":0.25}.",
                   propertyNames={"pattern": IDENT}, maxProperties=128,
                   additionalProperties=VALUE)
EVENTS = dict(type="array", maxItems=128, description="Timed parameter changes in rendered time.",
              items=obj(dict(seconds=number("Time from render start.", 0, 750),
                             id=string("Parameter ID.", pattern=IDENT),
                             value=dict(VALUE, description="Value in declared units.")),
                        ["seconds", "id", "value"]))
RATE = integer("Sample rate in Hz.", 8000, 192000, 48000)
BLOCK = integer("Audio callback size in frames.", 1, 65536, 128)
FFT = dict(type="integer", description="FFT length in samples, a power of two.",
           enum=[2 ** i for i in range(4, 19)])
STIMULUS = dict(
    signal=string("Test stimulus.", enum=["sine", "impulse", "noise", "sweep", "silence",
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
            max_bins=integer("Maximum consecutive frequency bins to return.", 1, 128, 64))

TOOLS = {}


def tool(command, title, description, fields, required=(), outputs=None):
    name = "wave_" + command
    read_only = command not in ("render", "generate")
    schema = obj(fields, required)
    if command in ("check", "inspect"):
        schema["oneOf"] = [{"required": ["path"]}, {"required": ["source"]}]
    if command == "render":
        schema["not"] = {"required": ["input", "signal"]}
    result = {"ok": {"type": "boolean"}, "error": {"type": "object"}}
    for key, kind in (outputs or {}).items():
        result[key] = {"type": kind}
    TOOLS[name] = dict(name=name, title=title, description=description, inputSchema=schema,
                       outputSchema=dict(type="object", properties=result, required=["ok"]),
                       annotations=dict(readOnlyHint=read_only, destructiveHint=False,
                                        idempotentHint=read_only, openWorldHint=False))


tool("capabilities", "Discover Wave", "Query the installed Wave CLI, available tools and local resource limits.",
     {}, outputs=dict(cli="object", limits="object", tools="array"))
tool("skill", "Read the Wave reference", "Get built-in examples, language syntax and DSP or tooling conventions.",
     dict(topic=string("Reference topic.", enum=["start", "syntax", "dsp", "ui", "audio", "agent"], default="start")))
tool("check", "Check a plugin", "Type-check a file or in-memory Wave source. Supply exactly one. Errors include source locations.",
     dict(path=PLUGIN, source=SOURCE),
     outputs=dict(name="string", params="integer", observations="array", symbols="integer"))
tool("inspect", "Inspect a plugin", "Get parameter IDs, ranges, units, observation taps and symbols. Supply exactly one of path or source.",
     dict(path=PLUGIN, source=SOURCE, symbol=dict(SYMBOL, description="Inspect just this definition."), **PAGE),
     outputs=dict(name="string", params="array", observations="array", symbols="array"))
tool("symbols", "List symbols", "Locate declarations, types and direct dependencies in a plugin.",
     dict(path=PLUGIN, query=string("Filter by name substring.", pattern=r"^[A-Za-z0-9_]{1,128}$"), **PAGE),
     ["path"], dict(symbols="array"))
tool("graph", "Trace dependencies", "Read a plugin's dependency graph. Use wave_affected for a single change.",
     dict(path=PLUGIN, **PAGE), ["path"], dict(dependencies="object"))
tool("affected", "Find affected symbols", "Find downstream symbols affected by changing a named symbol.",
     dict(path=PLUGIN, symbol=SYMBOL, direct=dict(type="boolean", description="Only direct users.", default=False), **PAGE),
     ["path", "symbol"], dict(dependents="array", direct="boolean"))
tool("generate", "Generate test audio", "Write a reproducible stereo float WAV. Audition it with wave_listen.",
     dict(out=OUT, **STIMULUS), ["signal", "out"], dict(output="string", frames="integer", rate="integer"))
tool("render", "Render a plugin", "Run a plugin on a signal (default sine) or input WAV (whole file by default, omit amp/freq/seed). Use wave_inspect for IDs and taps.",
     dict(path=PLUGIN, out=OUT, input=WAV, block=BLOCK, set=ASSIGNMENTS,
          tap=string("Render this observation instead of the main output.", pattern=IDENT),
          at=EVENTS, offset=number("Start within the input WAV in seconds.", 0, 720),
          tail=number("Append silence before processing to capture decay in seconds.", 0, 30, 0),
          **STIMULUS), ["path", "out"],
     dict(output="string", frames="integer", rate="integer", block="integer", faults="integer", metrics="object"))
tool("listen", "Listen to a short clip", "Return a PCM16 audio/wav block at original rate and channel count. Limited to 3 s and 96000 frames. No playback or file writes.",
     dict(path=WAV, offset=number("Start time in seconds.", 0, 1_000_000, 0),
          seconds=number("Requested preview duration in seconds.", 0.001, wav_clip.MAX_CLIP_SECONDS, 1)),
     ["path"], dict(rate="integer", channels="integer", frames="integer", truncated="boolean"))
tool("analyze", "Measure a WAV", "Measure loudness, peaks, RMS, stereo correlation, DC and clipping. Undefined values are null.",
     dict(path=WAV), ["path"], dict(peak="number", rms="number", lufs=MEASUREMENT,
                                   true_peak_dbtp=MEASUREMENT, correlation=MEASUREMENT))
tool("compare", "Compare two WAVs", "Compare reference A and candidate B at the same sample rate and length.",
     dict(a=dict(WAV, description="Reference WAV."), b=dict(WAV, description="Candidate WAV.")), ["a", "b"],
     dict(difference_rms="number", difference_dbfs=MEASUREMENT, correlation=MEASUREMENT, match_gain_db=MEASUREMENT))
tool("spectrum", "Measure a spectrum", "Get the global peak and aligned frequency and dBFS bins. Set hz for a single frequency.",
     dict(path=WAV, fft=dict(FFT, default=4096), channel=CHANNEL, hz=HZ, **BINS),
     ["path"], dict(hz=BIN_DATA, dbfs=BIN_DATA))
tool("spectrogram", "Measure a spectrogram", "Return a dBFS matrix page [window][bin]. Increase hop for long files.",
     dict(path=WAV, channel=CHANNEL, fft=dict(FFT, default=1024), hop=integer("Step in samples.", 1, cli.MAX_FRAMES, 256),
          start_window=integer("First time window, zero-based.", 0, cli.MAX_CELLS, 0),
          max_windows=integer("Maximum time windows to return.", 1, 12, 4), **BINS),
     ["path"], dict(dbfs="array"))
tool("response", "Measure impulse response", "Measure magnitude, phase and group delay. Nonlinear effects are stimulus-dependent.",
     dict(path=PLUGIN, rate=RATE, fft=dict(FFT, default=8192), channel=CHANNEL, hz=HZ,
          amp=number("Impulse amplitude, compensated in reported response.", 0.000001, 16, 1),
          set=ASSIGNMENTS, **BINS), ["path"],
     dict(hz=BIN_DATA, magnitude_db=BIN_DATA, phase_deg=BIN_DATA, group_delay_samples=BIN_DATA))
tool("harmonics", "Measure distortion", "Fit harmonics and estimate THD and THD+N for a stationary sinusoid with a known fundamental.",
     dict(path=WAV, channel=CHANNEL, freq=number("Fundamental in Hz, below Nyquist.", 0.001, 96000, 1000)),
     ["path"], dict(thd="number", harmonics="array"))
tool("bench", "Benchmark callbacks", "Measure native callback timing and deadline misses. Use a quiet machine and compare identical settings.",
     dict(path=PLUGIN, rate=RATE, block=BLOCK, set=ASSIGNMENTS,
          automate=dict(type="boolean", description="Alternate parameter targets each block.", default=False),
          iterations=integer("Measured callback count.", 10, 100000, 20000)), ["path"],
     dict(callback_ns="object", compile_ns="object", deadline_misses="integer"))
tool("test", "Test a plugin", "Run built-in checks and the plugin's sibling .test.json suite, if present.",
     dict(path=PLUGIN), ["path"], dict(checks="integer", faults="integer", cases="array"))


def validate(value, spec, label="arguments"):
    """Validate the subset of JSON Schema used above, then apply field defaults."""
    kind = spec["type"]
    if kind == "boolean":
        if type(value) is not bool:
            raise ValueError(f"Expected a boolean for {label}")
        return value
    if kind == "array":
        if not isinstance(value, list) or len(value) > spec["maxItems"]:
            raise ValueError(f"Expected a list of up to {spec['maxItems']} entries for {label}")
        return [validate(item, spec["items"], f"{label}[{i}]") for i, item in enumerate(value)]
    if kind == "object":
        if not isinstance(value, dict) or len(value) > spec.get("maxProperties", 256):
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
        for key, value in data.items():
            if isinstance(value, list) and len(value) == total:
                data[key] = value[bins]
        data["selection"] = {"bins": info}
    elif command == "spectrogram":
        rows = data["dbfs"]
        bins, bi = page(len(rows[0]), args["start_bin"], args["max_bins"])
        windows, wi = page(len(rows), args["start_window"], args["max_windows"])
        data["dbfs"] = [row[bins] for row in rows[windows]]
        data["selection"] = dict(bins=bi, windows=wi)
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


def render_source(args, supplied):
    if "input" in args:
        if any(k in supplied for k in ("freq", "amp", "seed")):
            raise ValueError("Omit freq, amp and seed when rendering a WAV input")
        for key in ("seconds", "freq", "amp", "rate", "seed"):
            if key not in supplied:
                del args[key]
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
        frames = wav_clip.frames(args["seconds"], rate)
        flags = ["--signal", args.get("signal", "sine")]
    if frames + wav_clip.frames(args["tail"], rate) > cli.MAX_FRAMES:
        raise ValueError(f"Render including tail exceeds {cli.MAX_FRAMES} frames")
    for event in args.get("at", []):
        flags.extend(["--at", "{seconds}:{id}={value}".format(**event)])
    return flags


def execute(name, arguments, cancelled):
    args = validate(arguments, TOOLS[name]["inputSchema"])
    command = name[5:]
    if command == "capabilities":
        backend = cli.run(["serve"], cancelled, ("capabilities", {}))
        limits = dict(listen_seconds=wav_clip.MAX_CLIP_SECONDS, listen_frames=wav_clip.MAX_CLIP_FRAMES,
                      input_frames=cli.MAX_FRAMES, spectrogram_cells=cli.MAX_CELLS,
                      timeout_seconds=cli.TIMEOUT)
        return dict(ok=True, cli=backend, tools=list(TOOLS), limits=limits,
                    paths="Within the caller's working directory. New .wav outputs only."), None
    if command == "listen":
        path = cli.input_file(args["path"], ".wav")
        return wav_clip.listen(path, args["offset"], args["seconds"])
    if "source" in args:
        params = {k: args[k] for k in ("source", "symbol") if k in args}
        data = cli.run(["serve"], cancelled, (command, params))
        return select(command, data, args), None

    if "hz" in args and ("start_bin" in arguments or "max_bins" in arguments):
        raise ValueError("Use hz for one frequency, or start_bin and max_bins for a page")
    argv = [command]
    if command == "skill":
        argv.append(args["topic"])
    elif command == "generate":
        argv.append(args["signal"])
    elif command == "compare":
        argv.extend(cli.audio_input(args[key])[0] for key in ("a", "b"))
    elif command in ("analyze", "harmonics", "spectrum", "spectrogram"):
        path, fmt = cli.audio_input(args["path"])
        argv.append(path)
        if command == "spectrogram":
            bins = args["fft"] // 2 + 1
            extra = max(0, fmt.frames - args["fft"])
            if (1 + extra // args["hop"]) * bins > cli.MAX_CELLS:
                minimum = 1 + extra // (cli.MAX_CELLS // bins)
                raise ValueError(f"Spectrogram too large. Use hop >= {minimum} or a shorter WAV.")
    else:
        path = cli.input_file(args["path"], ".wave")
        argv.append(path)
        if command == "test":
            # Wave automatically reads a sibling suite, even without --suite.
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
        if command == "render":
            argv.extend(render_source(args, arguments))

    # Never forward arbitrary flags or allow callers to name an executable.
    for key in ("rate", "seconds", "freq", "amp", "seed", "block", "fft", "hop", "iterations",
                "tap", "tail", "channel", "hz", "query"):
        if key in args:
            argv.extend(["--" + key, str(args[key])])
    for key, value in args.get("set", {}).items():
        argv.extend(["--set", f"{key}={value}"])
    if command in ("render", "generate"):
        return cli.write_wav(argv, args["out"], cancelled), None
    return select(command, cli.run(argv, cancelled), args), None

