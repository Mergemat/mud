# Portable desktop builds

`mud portable` writes a CMake source project for a VST3 effect and a standalone
app. The destination needs JUCE 8 and a C++17 build environment. The compiler
packages the kernel, editor, metadata, host and test sources. Trained weights,
local styles and graphics data travel inside the generated headers. Treat the
export as source code, including any model weights it contains.

## Export

Choose a new output directory for each export.

```sh
git clone https://github.com/Mergemat/low-fidelity.git ../low-fidelity
./mud portable ../low-fidelity/C60/Sound.mud --out out/C60
```

Move the whole directory to the target machine. The [C60 editor](https://github.com/Mergemat/low-fidelity/blob/main/C60/View.mudx) travels with its processor. The default inspector,
native controls, canvas handlers and analyzers use JUCE. HTML views and
Metal-only shaders need a different editor for portable builds. For
WGSL shaders use the Vulkan flag printed in the export's README and install
the Vulkan development files and a suitable driver. Without GPU rendering
the editor draws each shader's fallback fill.

## Linux

On Debian 12 the following packages cover the build tested here.

```sh
apt-get install build-essential clang cmake ninja-build pkg-config \
    libasound2-dev libfreetype6-dev libfontconfig1-dev libx11-dev \
    libxcomposite-dev libxcursor-dev libxext-dev libxinerama-dev \
    libxrandr-dev libxrender-dev libgl1-mesa-dev libxkbcommon-dev
```

From the exported directory, supply an absolute path to a JUCE 8 source
checkout. Omit `-DMUD_JUCE=...` if JUCE is already available as a CMake
package. Use a separate build directory for each target platform.

```sh
export CC=clang CXX=clang++ CMAKE_BUILD_PARALLEL_LEVEL=4
cmake -S host/portable -B build -G Ninja -DCMAKE_BUILD_TYPE=Release \
    -DMUD_JUCE=/path/to/JUCE
cmake --build build --target MUDProduct_VST3 MUDProduct_Standalone
```

For C60 the results are `build/MUDProduct_artefacts/Release/VST3/C60.vst3`
and `build/MUDProduct_artefacts/Release/Standalone/C60`. Copy the entire
VST3 directory when moving a bundle. These commands leave plugin folders
untouched.

## Windows

Use a Visual Studio developer shell with the C++ desktop workload and a
Windows SDK. The CMake project supports an MSVC generator. Windows compilation
and host loading have not been verified in this environment.

```powershell
cmake -S host/portable -B build -G "Visual Studio 17 2022" -A x64 -DMUD_JUCE=C:/src/JUCE
cmake --build build --config Release --target MUDProduct_VST3 MUDProduct_Standalone
```

Look under `build/MUDProduct_artefacts/Release` for the VST3 bundle and
standalone executable.

## Verify a product

The export includes a JUCE test host. Configure with
`-DMUD_PORTABLE_TESTS=ON`, build all targets and run
`ctest --test-dir build -C Release -V` in a graphical session. The test scans
the packaged VST3, loads it at 48 kHz, checks latency, compares 24,064
stereo frames against the generated kernel and opens the editor twice.
It uses default settings, an empty MIDI stream and no external key input.
Effects requiring a specific stimulus need additional listening or signal
tests. Linux also runs the analysis suite against the portable radix-2 FFT,
including stereo calibration, history, latency alignment and callback
allocation checks.

For a headless Linux run, install `xvfb xauth openbox x11-utils fonts-dejavu-core
python3` and run this from the repository with the export directory and
JUCE checkout as arguments.

```sh
CC=clang CXX=clang++ CMAKE_GENERATOR=Ninja \
    verification/portable/check.sh out/C60 /path/to/JUCE
```

The script configures the exported sources, runs both tests under a virtual
X11 server and starts the standalone app with temporary user settings. It
checks that a window opens. Audio-device I/O and live automation in a DAW
need their own checks on the target system.
