# Desktop builds

`mud build Sound.mud` builds a VST3 and standalone app locally. Run `mud validate Sound.mud --editor` from the same directory. Use the same `--out` on both commands. The CLI downloads a pinned JUCE checkout unless you set `MUD_JUCE_DIR`.

| Target | Build tools | Products |
| --- | --- | --- |
| macOS | Apple Command Line Tools | AU, VST3, app |
| Windows x64 | MSVC, Windows SDK, CMake 3.22+ | VST3, exe |
| Linux x64 or ARM64 | C++17, CMake 3.22+, development packages below | VST3, executable |

On macOS use `--universal` to include Apple Silicon and Intel in each bundle. On Apple Silicon with Rosetta, validate the Intel slice with `mud validate Sound.mud --editor --arch x86_64`. Mac signatures are ad hoc.

## Optional formats

`mud build Sound.mud --clap --aax` adds CLAP and AAX. CLAP targets all desktop platforms. AAX targets Windows and macOS only. With `--all`, Linux skips AAX. For exported CMake projects, configure with `-DMUD_AAX=ON` or `-DMUD_CLAP_EXTENSIONS=/path/to/recursive/clap-juce-extensions` and build the corresponding `MUDProduct_AAX` or `MUDProduct_CLAP` target. Validate these formats separately in a compatible host. See [distribution](THIRD-PARTY.md) for signing.

## Plugin versions

Set `version` in the project’s `mud.toml` before building. [Plugin version](../skills/mud/products.md#plugin-version) covers the accepted values and how to inspect them. [Low Fidelity](https://github.com/Mergemat/low-fidelity#releases) uses per-plugin tags to publish the same version on every platform.

## Local targets

`mud build` runs on your machine and needs no repository. Choose a target with `--target macos-universal`, `windows-x64`, `linux-x64` or `linux-arm64`. A matching host uses its native tools. Building Mac bundles requires macOS.

For another Windows or Linux target, set `MUD_TOOLCHAINS` to a directory of trusted CMake toolchain files named after the targets, such as `linux-arm64.cmake`. Supply Ninja and a host compiler for JUCE's build tools. The Mac CLI provides Ninja and CMake. Each file must select the target OS, architecture, compiler, linker and SDK.

- Linux needs a target sysroot with the development packages below, a matching archiver and pkg-config paths for the sysroot.
- Windows needs a compiler compatible with MSVC, the Windows SDK, C++ runtime and resource compiler. JUCE rejects MinGW.
- For WGSL include target Vulkan headers and libraries.

On a Mac with all three cross toolchains, `mud build Sound.mud --all` writes each target under `dist/<target>/`. Missing toolchain files stop the build before compilation. Cross builds leave out the optional VST3 scan manifest because JUCE generates it by loading the binary. Run a native build and validation on the destination OS for release packages.

## GitHub Actions

Run `mud init --ci` at the plugin repository root. Commit `.github/workflows/mud-build.yml` to the default branch. The workflow pins the MUD release matching the CLI version. That tag must exist on GitHub.

From a clean, pushed branch with GitHub CLI authenticated, run `mud ci build Sound.mud`. The command sends the branch, commit and entry path to GitHub Actions. Native runners build the same commit and check the packaged plugins. The CLI checks archive digests before moving the complete set and validation reports into `dist/<name>-<run-id>/`. Publishing is separate.

Use native MUDX and WGSL. Windows and Linux require Vulkan development files and a driver for shaders. CI uses Mesa software Vulkan on these runners. The Mac runner needs Metal for WGSL or Metal projects.

For tag releases the reusable workflow runs pluginval at strictness 10 on each VST3 and auval on the Mac AU. It saves validator logs separately. Pin a MUD revision containing these checks in the plugin repository.

## CLI archives

Extract the [release kit](../README.md#download-mud) and run `MUD/bin/mud self-install` (Windows uses `mud.exe`). On Apple Silicon you can also run `curl -fsSL https://mud.omarov.sh/install.sh | sh`. Both installers use one directory per user, shared by all projects. Use the command in `~/.local/bin` or add that directory to your user PATH. MUD leaves shell profiles unchanged.

- `~/.local/share/mud/versions/` holds each CLI alongside its matching skill. The installer checks a new build before switching `current`. The command at `~/.local/bin/mud` follows that switch. Windows uses a hard link for `mud.exe` and a junction for `current`.
- `mud guide` prints the workflow. Read a complete reference with `mud guide spectral` or a section with `mud guide spectral "Callback timing"`. Editors that need a skill directory can use `~/.local/share/mud/current/skills/mud`. Registration is optional.
- `sdk/` and `cache/` under the same MUD directory hold build tools and compiled kernels across updates. Run `mud doctor` to see their locations. Set `MUD_TOOLS_DIR` and `MUD_CACHE` to override them. Audio rendering uses MSVC on Windows and `clang++` on macOS and Linux. Override the compiler with `MUD_CXX`.

On upgrade from a flat installation, MUD verifies the old files, keeps them in a legacy version directory and removes only the old installer’s matching skill link. Custom skills and old caches stay in place. Run `mud setup` to populate the new SDK location when needed.

For a standalone kit use `mud self-install --prefix PATH` with a fresh directory outside the default prefix. This puts the CLI in `bin/`, the skill in `share/doc/mud/` and build data in `share/mud/` under that directory. The shell installer accepts `MUD_PREFIX` for the same purpose. Explicitly passing `~/.local` selects the user installation for compatibility with earlier updaters.

`mud --version` includes the Git revision on development builds. `mud doctor --json` shows the package version, build identifier, revision and optional formats.

## Export

`mud portable Sound.mud --out out/project` writes a self-contained CMake source tree for Windows or Linux. The destination needs JUCE 8 and the native build tools. Include any embedded samples, graphics and weights in your distribution review.

## Linux

On Debian 12 the following packages cover the build tested here.

```sh
apt-get install build-essential clang cmake ninja-build pkg-config \
    libasound2-dev libfreetype6-dev libfontconfig1-dev libx11-dev \
    libxcomposite-dev libxcursor-dev libxext-dev libxinerama-dev \
    libxrandr-dev libxrender-dev libgl1-mesa-dev libxkbcommon-dev libvulkan-dev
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
Windows SDK. For WGSL install the Vulkan SDK.

```powershell
cmake -S host/portable -B build -G "Visual Studio 17 2022" -A x64 -DMUD_JUCE=C:/src/JUCE
cmake --build build --config Release --target MUDProduct_VST3 MUDProduct_Standalone
```

Look under `build/MUDProduct_artefacts/Release` for the VST3 bundle and
standalone executable.

## Optional formats

`mud build Sound.mud --clap --aax` adds CLAP and AAX. CLAP supports all desktop targets. AAX targets Windows and macOS only. With `--all`, Linux skips AAX. For exported CMake projects, configure with `-DMUD_AAX=ON` or `-DMUD_CLAP_EXTENSIONS=/path/to/recursive/clap-juce-extensions` and add the corresponding `MUDProduct_AAX` or `MUDProduct_CLAP` target. Validate these formats separately in a compatible host. See [distribution](THIRD-PARTY.md) for signing.

The reusable desktop workflow runs pluginval at strictness 10 on staged VST3s for tag releases, plus auval for the Mac AU. It saves validator logs separately. Pin a MUD revision containing these checks in the plugin repository.

## Verify a product

The export includes a JUCE test host. Configure with
`-DMUD_PORTABLE_TESTS=ON`, build all targets and run
`ctest --test-dir build -C Release -V` in a graphical session. The test scans
the packaged VST3, loads it at 48 kHz, checks latency, compares 24,064
stereo frames against the generated kernel and opens the editor twice.
It uses default settings, sends note-on and note-off to MIDI plugins and leaves the sidechain silent.
Effects requiring a specific stimulus need additional listening or signal
tests. Linux also runs the analysis suite against the portable radix-2 FFT,
including stereo calibration, history, latency alignment and callback
allocation checks.

For a headless Linux run, install `xvfb xauth openbox x11-utils fonts-dejavu-core
python3` and run this from the repository with the export directory and
JUCE checkout as arguments.

```sh
CC=clang CXX=clang++ CMAKE_GENERATOR=Ninja \
    verification/portable/check.sh out/project /path/to/JUCE
```

The script configures the exported sources, runs both tests under a virtual
X11 server and starts the standalone app with temporary user settings. It
checks that a window opens. Audio-device I/O and live automation in a DAW
need their own checks on the target system.
