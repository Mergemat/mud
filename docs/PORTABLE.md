# Desktop Builds & Portable Export

MUD compiles `.mud` DSP kernels into native static libraries (`libmud_kernel.a`) with a minimal C++ metadata header (`plugin.hpp`), linked into JUCE 8 to produce native VST3, AU (macOS), and Standalone plugins.

## Prerequisites

Run `mud doctor` to check your machine:

```sh
./mud doctor
```

| Tool | Required for |
|---|---|
| `clang++` / `cmake` / `ninja` | Building native JUCE desktop plugins |
| JUCE 8 + `pluginval` | Fetched and SHA-256 verified via `mud bootstrap` into `.tools/` (or set `MUD_JUCE_DIR`) |

## Build & validate locally

```sh
./mud bootstrap                              # one-time pinned JUCE + pluginval download
./mud build Sound.mud --out dist -j 6        # builds VST3, AU (macOS), and Standalone
./mud validate Sound.mud --dist dist         # runs pluginval (strictness 5) on dist/<Name>.vst3
```

## Portable export

Export a self-contained directory containing `generated/libmud_kernel.a`, `generated/plugin.hpp`, `generated/metadata.json`, `generated/editor.html`, and `generated/editor.d.ts`:

```sh
./mud portable Sound.mud --out out/portable
```

Configure and build with CMake against any local JUCE 8 checkout:

```sh
cmake -S host -B out/build \
  -G Ninja -DCMAKE_BUILD_TYPE=Release \
  -DMUD_JUCE=/path/to/JUCE \
  -DMUD_NAME=Orbit -DMUD_CODE=Orbt \
  -DMUD_KERNEL_LIB=out/portable/generated/libmud_kernel.a
cmake --build out/build --parallel 6
```

### Linux system packages (Debian/Ubuntu)

```sh
apt-get install build-essential clang cmake ninja-build pkg-config \
  libasound2-dev libfreetype6-dev libfontconfig1-dev libx11-dev \
  libxcomposite-dev libxcursor-dev libxext-dev libxinerama-dev \
  libxrandr-dev libxrender-dev libgl1-mesa-dev libxkbcommon-dev libvulkan-dev
```

## Views & browser previews

```sh
./mud ui Sound.mud --out out/editor.html     # compile .mudx / WGSL view to HTML
./mud ui Sound.mud --out out/editor.d.ts     # emit TypeScript MudParams + MudBridge definitions
./mud web Sound.mud --out out/play.html      # bundle standalone browser preview
```

See [THIRD-PARTY.md](THIRD-PARTY.md) for JUCE and third-party licensing terms.
