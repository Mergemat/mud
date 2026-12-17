"""MUD's fixed vocabulary. Project-specific names and types come from source and inspect."""

TYPES = {
    "Float": "A dimensionless floating-point value.",
    "Hz": "Frequency in hertz.",
    "ms": "Duration in milliseconds. The literal 1s is equivalent to 1000ms.",
    "dB": "Level in decibels. Use gain(level) to get a linear multiplier.",
    "Bool": "A truth value, either true or false.",
}

KEYWORDS = {
    "plugin": "Declare one plugin with a name and a four-character code starting with an uppercase letter.",
    "param": "Expose a host control. An optional quoted display name follows its stable automation ID.",
    "in": "Set the inclusive parameter range, for example in 0..1.",
    "smooth": "Set the time used to smooth parameter changes.",
    "state": "Declare persistent per-channel state. Assignments take effect immediately.",
    "buffer": "Allocate a private delay line per channel with a fixed duration.",
    "fn": "Define a typed function. Each call site gets independent local state.",
    "return": "Return the typed function result.",
    "process": "Run once per sample for each channel, with both original inputs available.",
    "oversample": ("Run the processor at 1× to 32×. Use a fixed power of two or a Choice parameter, e.g. oversample quality offline 8; "
                   "Oversampling can reduce aliasing from nonlinear operations and costs additional CPU. "
                   "Use offline with a factor or another Choice for bounces."),
    "spectral": ("Use spectral name N for a callable transform or spectral N as the entry point. Choose a power of two from 128 to 8192. "
                 "Use a size or Choice and optional overlap 4, 8 or 16. Each can have an offline value or menu. "
                 "Add spread at the end of the header to reduce peak work at the cost of extra latency."),
    "let": "Bind a local value, optionally with a type annotation.",
    "observe": "Bind a read-only local in process and expose its value to render --tap.",
    "output": "Assign the current channel's output sample.",
    "tail": "Report an effect's decay time to the host, for example tail 5s;",
    "script": "Load a local .js file or mud:compare, mud:history or mud:presets before the editor.",
    "view": "Use a local .mudx file for a native scene, or .html for a browser editor.",
    "analysis": "Name read-only display sources such as before = spectrum(input); inside this block.",
    "include": "Insert declarations from a relative MUD file inside the plugin.",
}

TEMPO_VALUES = {
    "bpm": ("Float", "Host tempo in quarter notes per minute. Defaults to 120 when tempo is unavailable."),
    "beat": ("ms", "Duration of one quarter note. At 120 BPM this is 500ms. Use beat * 0.5 for an eighth note."),
    "hasTempo": ("Bool", "True when the host supplies valid tempo or render receives --bpm. False at fallback tempo."),
}

VALUES = {
    "input": ("Float", "The original sample of the current channel."),
    "sidechain": ("Float", "Current channel of the external stereo key. Zero when disconnected."),
    "otherSidechain": ("Float", "Opposite channel of the external stereo key."),
    "other": ("Float", "The original sample of the opposite channel."),
    "channel": ("Float", "The current channel index, 0 or 1."),
    "samplerate": ("Hz", "Processing sample rate. With oversampling, this is the host rate times the factor."),
    **TEMPO_VALUES,
    "pi": ("Float", "The constant π."),
    "tau": ("Float", "One turn in radians, 2π."),
    "true": ("Bool", "The Boolean value true."),
    "false": ("Bool", "The Boolean value false."),
}

FUNCTIONS = {
    "midiNote": ("midiNote(note) -> Float", "Held velocity from 0 to 1. Use a literal note number 0–127."),
    "midiCC": ("midiCC(controller) -> Float", "Last value from 0 to 1. Use a literal controller number 0–127."),
    "abs": ("abs(x)", "Absolute value."),
    "atan": ("atan(x: Float) -> Float", "Inverse tangent in radians."),
    "atan2": ("atan2(y: Float, x: Float) -> Float",
              "Return the signed angle of (x, y) in radians. Use atan2(imag, real) for bin phase."),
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

# The enclosing plugin determines whether a helper can read spectral inputs.
# Time-domain effects may declare a 'frequency' control or 'binMag' function.
FFT_SIZES = (128, 256, 512, 1024, 2048, 4096, 8192)
BIN_STATE = ("Each bin and channel keeps a separate value across FFT frames. "
             "Assignments take effect immediately. Use up to 64 state declarations.")
BIN_HELPER = ("A pure function can read both immutable input spectra and the current channel. "
              "Pass parameters explicitly. Local state is per call site, bin and channel.")
BIN_VALUES = {
    "bin": ("Float", "The current input bin index, from 0 (DC) through half the internal FFT length (Nyquist)."),
    "frequency": ("Hz", "The center frequency of this bin, equal to bin * resolution."),
    "resolution": ("Hz", "The frequency spacing between adjacent bins, equal to the host rate divided by the window size."),
    "hop": ("ms", "The time between FFT frames, equal to N / overlap host samples."),
    "magnitude": ("Float", "The linear peak magnitude of this channel's input bin."),
    "real": ("Float", "The real part of this channel's complex input bin."),
    "imag": ("Float", "The imaginary part of this channel's complex input bin."),
    "otherMagnitude": ("Float", "The linear peak magnitude of the opposite channel's input bin."),
    "otherReal": ("Float", "The real part of the opposite channel's input bin."),
    "otherImag": ("Float", "The imaginary part of the opposite channel's input bin."),
}
BIN_FUNCTIONS = {}
for prefix, channel in (("bin", "current"), ("otherBin", "opposite")):
    for suffix, field in (("Mag", "magnitude"), ("Real", "real part"), ("Imag", "imaginary part")):
        name = prefix + suffix
        BIN_FUNCTIONS[name] = (
            f"{name}(index: Float) -> Float",
            f"Read the {field} of the {channel} channel's input at an absolute bin index. "
            "Fractional indices interpolate linearly. Indices clamp to 0..N/2.",
        )
BIN_OUTPUTS = {
    "mask": "Multiply this complex bin by one linear gain. Assign mask once or write both realOut and imagOut.",
    "realOut": "Set the real part of the output bin. Assign both realOut and imagOut and omit mask.",
    "imagOut": "Set the imaginary part of the output bin. Assign both realOut and imagOut and omit mask.",
}
BIN_READS = {
    "channel": VOCABULARY["channel"],
    **{k: (21, f"{k}: {ty}", doc) for k, (ty, doc) in BIN_VALUES.items()},
    **{k: (3, sig, doc) for k, (sig, doc) in BIN_FUNCTIONS.items()},
}
BIN_VOCABULARY = {
    **BIN_READS,
    **{k: (5, f"{k}: Float", doc) for k, doc in BIN_OUTPUTS.items()},
}
