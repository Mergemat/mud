# Wave

A typed audio effects language. The installed `wave` CLI compiles one source file into a macOS VST3, Audio Unit and standalone app. It also renders WAV files and self-contained WebAudio players.

Start with the [authoring skill](SKILL.md) or run `wave skill`. Work in your own directory.

- [Language](language.md) covers types, state, functions and stereo.
- [Views](views.md) covers the HTML, Canvas and WebGL bridge.
- [Measurements](audio.md) covers listening, tests and benchmarks.

Run `wave COMMAND --help` for options. The compiler and renderer work offline. Native builds require the Mac tools. A first web build may download the WASI SDK.
