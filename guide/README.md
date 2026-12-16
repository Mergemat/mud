# Wave

Wave is a typed language for real-time audio effects. Run the installed `wave` command in your own project directory.

Start with the [authoring skill](SKILL.md). Use `wave guide` for a quick tour or `wave describe COMMAND` for one operation.

- [Language](language.md) explains sample processing, types, functions and state.
- [Spectral DSP](spectral.md) explains complex FFT bins, state and latency.
- [Views](views.md) covers the full-rate audio bridge, WebGL and testing.
- [Measurements](audio.md) covers listening, overlays, tone probes, sweeps and echo timing.
- [Products](products.md) covers local builds, offline playback and host validation.

`wave doctor` reports build support. Checking and rendering work offline with the Mac compiler tools. On a new machine `wave setup` prepares native packaging. A first web build may download the WASI SDK.
