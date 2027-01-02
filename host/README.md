# Native CLAP-first host (`host/clap` + `host/ui`)

The CLI and portable exports share the MIT CLAP-first host in `host/clap/` and the 3-OS embedded child-view shims in `host/ui/`. See [native builds](../docs/PORTABLE.md) for prerequisites and commands.

## Architecture

- **`pkg/mud_plugin` (pure Blood):** Implements the CLAP v1.2 plugin instance lifecycle, audio/note ports, sample-accurate event handling with chunked linear/log parameter ramps, dynamic latency tracking with latency-matched dry bypass, UTF-8 JSON `mud.state` v1 serialization, `.mudpreset` v1 `PresetManager`, and lock-free SPSC audio analysis ring (`AnalysisRing`).
- **`pkg/mud_ui` (pure Blood):** Renders all 13 `mud.View` node types (`Box`, `Ellipse`, `Path`, `Text`, `Value`, `Readout`, `Spectrum`, `Knob`, `Slider`, `Select`, `Toggle`, `XYPad`, `Shader`) plus the automatic 36 px top `PresetChromeBar` into premultiplied RGBA8 HiDPI framebuffers with static background caching, inline text editing, hierarchical popup menus, and atomic undo/redo.
- **`host/clap/`:** Thin C11 CLAP entry shim (`mud_clap_shim.c`), `CLAP_EXT_GUI` bridge (`mud_gui_bridge.c`), binary asset embedding (`embed_data.cmake`), `clap-wrapper` build rules (`CMakeLists.txt`) producing `.clap`, `.vst3`, `.component` (AUv2 on macOS), and Standalone apps, plus `mud-clap-probe` (`probe.c`).
- **`host/ui/`:** Minimal native child-view shims (`macos_view.mm` using dynamically allocated per-plugin `NSView` classes via `objc_allocateClassPair` + offscreen Metal WGSL shader runner, `win32_view.c` using per-plugin `WNDCLASSEXW` child `HWND`, and `x11_view.c` using X11 child windows with CLAP timer/fd support).

## Platform notes

- **macOS:** Builds `.clap`, `.vst3`, `.component` (AUv2), and `.app` (Standalone). Each plugin allocates a collision-free Objective-C `NSView` subclass at runtime keyed by plugin ID so multiple MUD plugins coexist safely in Logic Pro and other AU/CLAP hosts.
- **Windows:** Builds `.clap`, `.vst3`, and Standalone `.exe` alongside the Blood `cdylib` DLL (`mud_<Name>_<Code>.dll`), permanently pinned via `GET_MODULE_HANDLE_EX_FLAG_PIN` so host `FreeLibrary` calls never unload process-level Blood runtime state.
- **Linux:** Builds `.clap`, `.vst3`, and Standalone executable with X11 embedded views and `CLAP_EXT_TIMER_SUPPORT` ticks.

## Host latency, bypass, and state

- Parameters use stable IDs, physical values in DSP/UI space, and CLAP enum indices for choice parameters.
- DAW session state is serialized as versioned UTF-8 JSON (`mud.state` v1) storing live parameter values by stable ID, bypass state, session data, and preset provenance/baseline independently of on-disk `.mudpreset` files.
- Latency-matched dry bypass keeps the wet DSP warm during bypass and applies an equal-delay dry path with click-free crossfades; explicit `reset()` clears both wet and dry delay state.
