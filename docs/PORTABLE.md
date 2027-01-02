# Native builds

Run these commands in the project directory on the machine you’re targeting. The CLI, bundled compiler, and host must come from the same kit.

```sh
mud doctor
mud build src/plugin.blood --out dist --validate
```

MUD includes MIT `clap`, `clap-wrapper`, the Steinberg VST3 SDK, Apple AudioUnitSDK (macOS), and `pluginval` in the kit’s `sdk` directory. All projects use that copy, including the first build. Builds and validation work offline with the platform tools installed. Every platform needs CMake 3.22 or newer. Use `MUD_TOOLS_DIR` to select a different SDK directory, or `MUD_CLAP_SDK_DIR` / `MUD_CLAP_WRAPPER_DIR` for custom checkouts.

`mud doctor` and `mud build` look for CMake 3.22+ and Ninja on PATH, then in the selected SDK and `~/.local/share/mud/sdk`. Windows desktop builds use Visual Studio without Ninja. MUD uses local tools without changing your shell or downloading anything. `mud doctor` prints any setup issues and exits 1 if it finds one. Use `mud doctor --json` to see every check, including optional tools.

Repeated exports preserve unchanged generated files. The Blood CLAP+UI artifact cache is keyed by the plugin sources, `mud_plugin` + `mud_ui` runtime, compiler version, architecture, and target. Set `MUD_CACHE_DIR` to choose its location.

MUD removes temporary staging directories after a build succeeds or fails. Only completed artifacts are retained, and the cache automatically prunes oldest entries once it reaches its limit.

| Build machine | Toolchain | Products in `dist` |
|---|---|---|
| Windows x64 | LLVM, Visual Studio C++ build tools and Windows SDK | CLAP, VST3, standalone EXE, and DSP/UI DLL |
| Linux x64 or arm64 | Clang, Ninja, and X11/ALSA development libraries | CLAP, VST3, and standalone executable |
| macOS Apple Silicon | Xcode Command Line Tools and Ninja | CLAP, VST3, Audio Unit (AUv2), and standalone app |

**Windows** — Run `MUD\bin\mud.cmd` directly or add the kit’s `bin` directory to PATH. Copy the whole `.vst3` directory or `.clap` + sibling `mud_*.dll` into your DAW’s scan path. For the standalone app, keep the matching `mud_*.dll` beside the EXE.

**Linux** — On Ubuntu 24.04, install the desktop dependencies with

```sh
sudo apt-get install build-essential clang cmake ninja-build pkg-config \
  libasound2-dev libx11-dev libxext-dev
```

**Validation** — With `--validate`, the build runs `mud-clap-probe` against the `.clap` bundle (verifying descriptor, audio/note ports, parameter round-trips, finite audio processing, `mud.state` v1 round-trip, and `CLAP_EXT_GUI` creation/sizing/resizing) and runs `pluginval --strictness-level 5` against the `.vst3` bundle where `pluginval` is present. For headless Linux CI, install `xvfb` and `xauth` and run `xvfb-run -a mud build src/plugin.blood --out dist --validate`.

## Building MUD from source

Contributors can prepare a checkout once with `cmake -DMUD_SDK=build/sdk -P scripts/desktop-sdk.cmake`. This packaging step verifies the pinned downloads (`clap`, `clap-wrapper`, `vst3sdk`, `AudioUnitSDK` on macOS, `wil` on Windows, `rtaudio`/`rtmidi` on Linux, and `pluginval`). To package offline, set `MUD_SDK_ARCHIVES` to a directory containing the pinned release archives. The checkout launcher uses `build/sdk` when present.

## Use the host directly

`mud build --portable` exports the compiled Blood CLAP+UI library (`libmud_kernel.a` on macOS/Linux, `mud_<Name>_<Code>.dll` on Windows), `metadata.json`, `editor.json`, and `presets.json`. The export targets the current OS and CPU and writes to `out/portable/generated` by default. From a source checkout, run:

```sh
mud build --portable src/plugin.blood --out out/portable
cmake -S host/clap -B out/native -DMUD_GENERATED=out/portable/generated -DMUD_SDK_DIR="$PWD/build/sdk" -DCMAKE_BUILD_TYPE=Release
cmake --build out/native --config Release --parallel 4
cmake --install out/native --config Release --prefix dist
```

Review [third-party licenses and distribution requirements](THIRD-PARTY.md) before shipping a product.
