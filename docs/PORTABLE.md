# Native builds

Run these commands in the project directory on the machine you’re targeting. The CLI, bundled compiler and host must come from the same kit.

```sh
mud doctor
mud build src/plugin.blood --out dist --validate
```

MUD includes JUCE and the VST3 validator in the kit’s `sdk` directory. All projects use that copy, including the first build. Builds and validation work offline with the platform tools installed. Every platform needs CMake 3.22 or newer. Use `MUD_TOOLS_DIR` to select a different SDK directory or `MUD_JUCE_DIR` for an existing JUCE checkout.

`mud doctor` and `mud build` look for CMake 3.22+ and Ninja on PATH, then in the selected SDK and `~/.local/share/mud/sdk`. Windows desktop builds use Visual Studio without Ninja. MUD uses local tools without changing your shell or downloading anything. `mud doctor` prints any setup issues and exits 1 if it finds one. Use `mud doctor --json` to see every check, including optional tools.

Repeated exports preserve unchanged generated files. The kernel cache is keyed by the generated DSP, compiler, architecture and target. Set `MUD_CACHE_DIR` to choose its location. On macOS, Ninja builds also share JUCE objects with matching preprocessed sources and compiler flags. Plugin wrappers are compiled separately.

MUD removes the temporary source tree and its private Blood cache after a kernel build succeeds or fails. Only completed kernels and reusable JUCE objects are retained. Changing the compiler version invalidates cached kernels. When either the kernel or JUCE cache reaches 256 completed products, the next build that checks it removes the oldest products by modification time until 192 remain. Files with unrelated names and in-progress builds are left alone.

| Build machine | Toolchain | Products in `dist` |
|---|---|---|
| Windows x64 | LLVM, Visual Studio C++ build tools and Windows SDK | VST3, standalone EXE and DSP DLL |
| Linux x64 or arm64 | Clang, Ninja and the desktop libraries below | VST3 and standalone executable |
| macOS Apple Silicon | Xcode Command Line Tools and Ninja | VST3, Audio Unit and standalone app |

**Windows** — Run `MUD\bin\mud.cmd` directly or add the kit’s `bin` directory to PATH. For shader views install the Vulkan SDK. Copy the whole `.vst3` directory into your DAW’s scan path. Its DSP DLL lives inside the bundle. For the standalone app, keep the matching `mud_*.dll` beside the EXE.

**Linux** — On Ubuntu 24.04, install the desktop dependencies with

```sh
sudo apt-get install build-essential clang cmake ninja-build pkg-config \
  libasound2-dev libfreetype6-dev libfontconfig1-dev libx11-dev \
  libxcomposite-dev libxcursor-dev libxext-dev libxinerama-dev \
  libxrandr-dev libxrender-dev libgl1-mesa-dev libvulkan-dev
```

**Validation** — With `--validate`, the build loads the resulting VST3 in a separate process. A validation failure returns exit code 1. Windows, macOS and Linux x64 use pluginval at strictness 5. Linux arm64 builds a native JUCE host that checks plugin identity, restores state and processes variable block sizes at three sample rates. For headless Linux CI, install `xvfb` and `xauth` and run `xvfb-run -a mud build src/plugin.blood --out dist --validate`.

## Building MUD from source

Contributors can prepare a checkout once with `cmake -DMUD_SDK=build/sdk -P scripts/desktop-sdk.cmake`. This packaging step verifies the pinned downloads. To package offline, set `MUD_SDK_ARCHIVES` to a directory containing `JUCE.tar.gz` and the matching `pluginval_macOS.zip`, `pluginval_Linux.zip` or `pluginval_Windows.zip`. Linux arm64 builds its probe from the included source. The checkout launcher uses `build/sdk` when present.

## Use the host directly

`mud build --portable` exports the native DSP library, C++ adapter, metadata and editor. The export targets the current OS and CPU. It skips the JUCE build and writes to `out/portable/generated` by default. You can use the exported files in your own C++ project or with the same CMake project as `mud build`. From a source checkout, run

```sh
mud build --portable src/plugin.blood --out out/portable
cmake -S host -B out/native -DMUD_GENERATED=out/portable/generated -DMUD_JUCE="$PWD/build/sdk/JUCE" -DCMAKE_BUILD_TYPE=Release
cmake --build out/native --config Release --parallel 4
cmake --install out/native --config Release --prefix dist
```

## MIDI output in a custom host

When `metadata.json` declares `midi_output`, attach a persistent `mud::Kernel::MidiOutput` to `kernel.events`. Call `begin()` on this output once per host callback. If input events or automation split the callback, call `kernel.process` for each span. Read `events[0..count)` after the last span. Each entry contains a callback-relative `frame` and three MIDI bytes in `data`.

Call `release()` after `begin()` on bypass or reset to emit note-offs for held keys. Call `kernel.resetMidiOutput()` to clear the corresponding send history. The adapter stores up to 2048 messages per callback. On `dropped`, release held keys and reset send history at the next callback. The bundled desktop host handles this automatically.

Review [third-party licenses and distribution requirements](THIRD-PARTY.md) before shipping a product.
