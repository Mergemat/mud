# Wave 0.1 • implementation specification

Build a typed, sample-oriented language for composing native audio effects from primitives. Give a producer the same engine for a listening test, a measured experiment, and a DAW session. Give an agent a structured route from source to evidence. The first release targets Apple Silicon macOS. All examples are original.

## Source contract

```wave
plugin Glide "Wgld" {
    param time: ms = 240ms in 1ms..900ms smooth 20ms;
    param feedback: Float = 0.4 in 0..0.95;
    param mix: Float = 0.3 in 0..1;
    state tone = 0;
    buffer tape = 1s;
    fn blend(a: Float, b: Float, w: Float) -> Float {
        return a + (b - a) * w;
    }
    process {
        let echo = read(tape, time);
        tone = tone + 0.4 * (echo - tone);
        write(tape, input + tanh(tone * feedback));
        observe wet = tone;
        output = blend(input, tone, mix);
    }
}
```

One plugin, ASCII identifier, explicit four-character alphanumeric code starting with uppercase. Parameter identifiers persist across DAW sessions. Literals include Float, Hz, ms, s, dB and Bool. Time normalizes to milliseconds. Use semicolons and // comments. Arithmetic preserves physical dimensions where defined. Explicit gain(dB) returns a linear scalar. sin, cos, exp, sqrt, tanh, abs, min, max, clamp, lerp, pow, floor, fract, log, log10, select and phasor(Hz) form the working vocabulary. Builtins include pi, tau, samplerate (Hz), channel (0 or 1), input (current), other (opposite). Typed pure functions support local lets, return and composition. Model declarations, processor body, and custom view can live in separate files using top-level include "relative.wave"; inside the plugin block (textual declaration fragments). Optional view "relative.html"; declares an inlineable HTML document using the Wave bridge. Optional tail 5s; reports a decay time. A usable parameter editor is generated when omitted.

Execute process once per frame per channel, preserving both original inputs until both outputs are computed. State and buffers are private per channel. State changes take effect immediately. Each buffer advances on its single write per frame. Read taps are causal, linearly interpolated and clamped. No implicit graph of high-level effects. Explicit parameter smoothing. Each phasor call site owns a phase accumulator. No file, networking, allocation, recursion, blocking or dynamic loops inside process. Reject invalid units and cyclic dependencies. Guard unsafe numeric results at state, buffer and output boundaries. Report recoveries. Compiler diagnostics carry stable codes, files, 1-based line and column.

## Product contracts

- Rust frontend and CLI. Generate a bounded C++17 kernel for Clang/LLVM with no source interpolation outside validated tokens. Share the kernel between a cached offline library and JUCE VST3, AU and standalone products. Preparation owns allocations. Host recalls parameter state, automation publishes block targets, GUI cannot stall audio. Target mono and stereo at common sample rates.
- Full custom WebKit UI through HTML, Canvas, WebGL/GLSL, pointer events and JS. The same document runs in a self-contained preview. Bridge gestures forward parameter changes and paint host updates and metering. A custom Parallax stereo echo demonstrates this. No required network.
- Agent-facing CLI emits JSON to stdout, diagnostics to stderr on failure. A persistent newline JSON service exposes source queries and measured renders. Machine-readable symbol, dependency and parameter metadata, definition edits and docs. Editor protocol and MCP adapters share these contracts.
- Lab supports floating-point WAV rendering and observation taps, reproducible test sources, automation, spectra, phase and magnitude response, group delay, LUFS, true peak, stereo correlation, distortion and aural comparisons. Report the stimulus, sample rate, block size and caveats. Plugin tests include independent numerical references, host load and state checks, malformed input and parameter extremes.
- Performance evidence includes release compiler timings, native kernel callback distributions, throughput, deadline misses and setup conditions. Report cold and cached work separately. Keep artifacts and reproduction commands with the report.

## Acceptance

From a clean checkout build the CLI, check and inspect a plugin, render and listen, verify quantitative expectations, preview the UI, package all three macOS products, load native formats with real validators, and have independent T3 threads use the public tools. Record observed limitations. A developer release is locally signed. Distribution signing, other operating systems, MIDI instrument hosting and a self-hosted compiler remain separate milestones.
