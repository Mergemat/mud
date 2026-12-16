# Wave for Apple Silicon

This is a local developer build for macOS. It uses ad hoc signatures.
The products have no Developer ID identity or notarization.

## Use the CLI

From the expanded Wave folder run the following in a shell.

```sh
export PATH="$PWD/bin:$PATH"
wave doctor
wave guide syntax
```

Use `wave setup` if the native build tools are missing. The first setup
and WebAssembly build require internet access. The Apple command line
tools provide the C++ compiler. The editor extension is included as a
VSIX. Use “Extensions: Install from VSIX” in Visual Studio Code.

For a fresh plugin project, point an agent to `share/doc/wave/SKILL.md`
and give it the sound you want. The command works from other directories.
Start with `wave new MyEffect.wave`, then `wave test MyEffect.wave`.
`wave audition MyEffect.wave` records the output and generates plots.
Use a new name for each trial to keep earlier renders.

## Open the complete kit

The CLI archive contains the tools and guide. The full kit also includes
the following files.

- Open `Listen.html` in a browser to compare all five effects. Keep the
  adjacent audio file and folders together. Start at a low playback level.
  The Performance and Agent trials tabs contain the measured results.
- Open a named player such as `Lumen.html` to adjust parameters, choose
  a different recording or export a WAV. Each player works on its own.
- Read `examples/` for the editable processors and views. Look in
  `Plugins/` for the local AUv2, VST3 and standalone Mac products.
  Opening the listening page requires no installation or audio input.
- `Wave-source.zip` includes the language, full reference, test harnesses,
  toolchain sources and performance reports. Read `docs/RELEASE.md` and
  `docs/THIRD-PARTY.md` in that archive before distributing products.

Check file integrity after extraction with `shasum -a 256 -c SHA256SUMS`.
The checksums detect file changes. Authenticating a publisher requires a separate signature.
