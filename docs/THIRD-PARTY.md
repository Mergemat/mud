# Dependencies and distribution

MUD’s own source code, Blood packages (`mud`, `mud_core`, `mud_plugin`, `mud_ui`), host shims (`host/clap`, `host/ui`), and examples use the [MIT License](../LICENSE). You can sell your plugins and keep their source private. Include MUD’s copyright and permission notice with copies or substantial portions of MUD that you distribute. Third-party dependencies have their own terms.

## WGSL build tool

The SDK bundles `mud-naga`, a build-time tool using [Naga](https://crates.io/crates/naga) and the SPIR-V definitions used by Naga. Versions are pinned in [Cargo.lock](../tools/mud-naga/Cargo.lock). SDK archives include `NAGA-NOTICES.txt` for these dependencies. See [native shaders](SHADERS.md).

## Native desktop plugins (CLAP, clap-wrapper, VST3, AudioUnitSDK)

The desktop plugin host in `host/clap/` and `host/ui/` is built exclusively on permissive dependencies:

- **[CLAP](https://github.com/free-audio/clap)** 1.2.11 — MIT License
- **[clap-wrapper](https://github.com/free-audio/clap-wrapper)** v0.18.0 — MIT License
- **[Steinberg VST3 SDK](https://github.com/steinbergmedia/vst3sdk)** v3.8.0_build_66 — MIT License (core interfaces and public SDK)
- **[Apple AudioUnitSDK](https://github.com/apple/AudioUnitSDK)** 1.1.0 (macOS AUv2) — BSD-3-Clause License
- **[Microsoft WIL](https://github.com/microsoft/wil)** v1.0.240803.1 (Windows Standalone) — MIT License
- **[RtAudio](https://github.com/thestk/rtaudio)** 6.0.1 & **[RtMidi](https://github.com/thestk/rtmidi)** 6.0.0 (Linux Standalone) — MIT License

Built plugin binaries (`.clap`, `.vst3`, `.component`, Standalone) link only MIT/BSD host code, the Blood plugin runtime (`mud_plugin` + `mud_ui`), and standard OS system frameworks. There is no copyleft dependency in shipped plugin binaries.

## Optional validation tool (`pluginval`)

Desktop kits on macOS, Windows, and Linux x64 optionally include Tracktion’s unmodified [pluginval 1.0.4](https://github.com/Tracktion/pluginval/releases/tag/v1.0.4) in `sdk/pluginval` as a separate command-line test program under [GPLv3](licenses/GPL-3.0.txt). `pluginval` is never linked into built plugins. The [corresponding source and build instructions](https://github.com/Tracktion/pluginval/tree/v1.0.4) are available at no charge:

```sh
git clone --branch v1.0.4 --recursive https://github.com/Tracktion/pluginval.git
```

All platforms also include `mud-clap-probe` (`host/clap/probe.c`, MIT) for CLAP audio, state, and `CLAP_EXT_GUI` smoke validation.

## Signing & notarization

Local macOS builds use ad-hoc signatures for testing. For public distribution on macOS, sign bundles with a Developer ID Application certificate and notarize via `notarytool`; on Windows, sign with Authenticode (`SignTool`). See [Apple’s notarization docs](https://developer.apple.com/documentation/security/resolving-common-notarization-issues) and [Microsoft SignTool](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool).
