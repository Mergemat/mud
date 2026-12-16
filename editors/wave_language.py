"""Wave's fixed vocabulary. Project-specific names and types come from source and inspect."""

TYPES = {
    "Float": "A dimensionless floating-point value.",
    "Hz": "Frequency in hertz.",
    "ms": "Duration in milliseconds. The literal 1s is equivalent to 1000ms.",
    "dB": "Level in decibels. Use gain(level) to get a linear multiplier.",
    "Bool": "A truth value, either true or false.",
}

KEYWORDS = {
    "plugin": "Declare one plugin with a name and a four-character code starting with an uppercase letter.",
    "param": "Expose a numeric control to the host. Its identifier is part of saved sessions.",
    "in": "Set the inclusive parameter range, for example in 0..1.",
    "smooth": "Set the time used to smooth parameter changes.",
    "state": "Declare persistent per-channel state. Assignments take effect immediately.",
    "buffer": "Allocate a private delay line per channel with a fixed duration.",
    "fn": "Define a pure function with typed arguments and a result type.",
    "return": "Return the result of a pure function.",
    "process": "Run once per sample for each channel, with both original inputs available.",
    "let": "Bind a local value, optionally with a type annotation.",
    "observe": "Expose a named signal for offline rendering with --tap.",
    "output": "Assign the current channel's output sample.",
    "tail": "Report an effect's decay time to the host, for example tail 5s;",
    "view": "Use a relative HTML file for the plugin's custom parameter editor.",
    "include": "Insert declarations from a relative Wave file inside the plugin.",
}

VALUES = {
    "input": ("Float", "The original sample of the current channel."),
    "other": ("Float", "The original sample of the opposite channel."),
    "channel": ("Float", "The current channel index, 0 or 1."),
    "samplerate": ("Hz", "The host sample rate."),
    "pi": ("Float", "The constant π."),
    "tau": ("Float", "One turn in radians, 2π."),
    "true": ("Bool", "The Boolean value true."),
    "false": ("Bool", "The Boolean value false."),
}

FUNCTIONS = {
    "abs": ("abs(x)", "Absolute value."),
    "atan": ("atan(x: Float) -> Float", "Inverse tangent in radians."),
    "ceil": ("ceil(x: Float) -> Float", "Round up to the nearest integer."),
    "clamp": ("clamp(x, low, high)", "Limit a value to an interval."),
    "cos": ("cos(x: Float) -> Float", "Cosine of an angle in radians."),
    "exp": ("exp(x: Float) -> Float", "The natural exponential of x."),
    "exp2": ("exp2(x: Float) -> Float", "Raise two to the power x."),
    "floor": ("floor(x: Float) -> Float", "Round down to the nearest integer."),
    "fract": ("fract(x: Float) -> Float", "Fractional part of x."),
    "gain": ("gain(level: dB) -> Float", "Convert decibels to linear gain. 0dB gives unity gain."),
    "lerp": ("lerp(a, b, weight: Float)", "Interpolate from a to b."),
    "log": ("log(x: Float) -> Float", "Natural logarithm."),
    "log2": ("log2(x: Float) -> Float", "Base-2 logarithm."),
    "log10": ("log10(x: Float) -> Float", "Base-10 logarithm."),
    "max": ("max(a, b)", "The larger of two values."),
    "min": ("min(a, b)", "The smaller of two values."),
    "phasor": ("phasor(frequency: Hz) -> Float", "Generate a phase ramp. Each call site owns its phase."),
    "pow": ("pow(base, exponent)", "Raise base to a power."),
    "read": ("read(buffer, delay: ms) -> Float", "Read a causal, linearly interpolated delay tap."),
    "round": ("round(x: Float) -> Float", "Round to the nearest integer."),
    "select": ("select(condition: Bool, a, b)", "Choose a when the condition is true, otherwise b."),
    "sin": ("sin(x: Float) -> Float", "Sine of an angle in radians."),
    "sqrt": ("sqrt(x: Float) -> Float", "Square root."),
    "tan": ("tan(x: Float) -> Float", "Tangent of an angle in radians."),
    "tanh": ("tanh(x: Float) -> Float", "Hyperbolic tangent."),
    "write": ("write(buffer, sample: Float)", "Write and advance a delay line once per frame."),
}

# LSP CompletionItemKind values: keyword, class, constant and function.
VOCABULARY = {
    **{k: (14, k, v) for k, v in KEYWORDS.items()},
    **{k: (7, k, v) for k, v in TYPES.items()},
    **{k: (21, f"{k}: {ty}", doc) for k, (ty, doc) in VALUES.items()},
    **{k: (3, sig, doc) for k, (sig, doc) in FUNCTIONS.items()},
}
