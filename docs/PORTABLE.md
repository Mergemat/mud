# Native builds

Run these commands in the project directory on the machine you’re targeting. The CLI, bundled compiler and host must come from the same kit.

```sh
mud doctor
mud bootstrap
mud build Sound.mud --out dist
mud validate Sound.mud --dist dist
```

Every platform needs CMake 3.22 or newer. Bootstrap verifies the SDK archives and caches them under `.tools`. Set `MUD_TOOLS_DIR` to share that cache across projects. Use `MUD_JUCE_DIR` to select an existing JUCE checkout.

Repeated exports preserve unchanged generated files. The kernel cache is keyed by the generated DSP, compiler, architecture and target. Set `MUD_CACHE_DIR` to choose its location. On macOS, Ninja builds also share JUCE objects with matching preprocessed sources and compiler flags. Plugin wrappers are compiled separately.

MUD removes the temporary compiler workspace after each kernel build. When either the kernel or JUCE cache reaches 256 completed products, the next build that checks it removes the oldest products by modification time until 192 remain. Files with unrelated names and in-progress builds are left alone.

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

**Validation** — The validator loads the VST3 in a separate process. Windows, macOS and Linux x64 use pluginval at strictness 5. Linux arm64 builds a native JUCE host that checks plugin identity, restores state and processes variable block sizes at three sample rates. For headless Linux CI, install `xvfb` and `xauth` and run `xvfb-run -a mud validate Sound.mud --dist dist`.

## Use the host directly

`mud portable` exports the native DSP library, C++ adapter, metadata and editor. The export targets the current OS and CPU. Use the same CMake project as `mud build`. From a source checkout, run

```sh
mud portable Sound.mud --out out/portable
cmake -S host -B out/native -DMUD_GENERATED=out/portable/generated -DMUD_JUCE=.tools/JUCE -DMUD_TOOLS=.tools -DCMAKE_BUILD_TYPE=Release
cmake --build out/native --config Release --parallel 4
cmake --install out/native --config Release --prefix dist
```

Review [third-party licenses and distribution requirements](THIRD-PARTY.md) before shipping a product.
