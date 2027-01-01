# Dependencies and distribution

MUD’s own source code and examples use the [MIT License](../LICENSE). You can sell your plugins and keep their source private. Include MUD’s copyright and permission notice with copies or substantial portions of MUD that you distribute. Third-party dependencies have their own terms.

## WGSL build tool

The SDK bundles `mud-naga`, a build-time tool using [Naga](https://crates.io/crates/naga) and the SPIR-V definitions used by Naga. Versions are pinned in [Cargo.lock](../tools/mud-naga/Cargo.lock). SDK archives include `NAGA-NOTICES.txt` for these dependencies. See [native shaders](SHADERS.md).

## Native desktop plugins (JUCE & pluginval)

The desktop adapter in `host/` uses [JUCE](https://github.com/juce-framework/JUCE/tree/677fe413279636cbd764e2a4a1b9a266e390c489) 8.0.18. JUCE offers [commercial and AGPLv3 licensing](https://juce.com/legal/juce-8-licence/). Review JUCE’s terms before distributing built plugin binaries. See `sdk/JUCE/LICENSE.md` and the bundled SDK notices (including VST3). Apple frameworks and platform toolchains have separate terms.

The `mud` Blood SDK, offline kernel runner, analysis lab, plot renderer, and WGSL shader translator operate independently of JUCE.

The kit includes the JUCE source tree and its notices in `sdk/JUCE`. See the [AGPLv3 text](licenses/AGPL-3.0.txt). On Linux arm64 the kit includes the MUD validator in `sdk/probe` and its build files and source in `host/probe`.

Other platforms include Tracktion’s unmodified [pluginval 1.0.4](https://github.com/Tracktion/pluginval/releases/tag/v1.0.4) in `sdk/pluginval` as a separate program under [GPLv3](licenses/GPL-3.0.txt). The [corresponding source and build instructions](https://github.com/Tracktion/pluginval/tree/v1.0.4) are available at no charge. To retrieve the release with its pinned JUCE submodule, run

```sh
git clone --branch v1.0.4 --recursive https://github.com/Tracktion/pluginval.git
```

## Signing & notarization

Local macOS builds use ad-hoc signatures for testing. For public distribution on macOS, sign bundles with a Developer ID Application certificate and notarize via `notarytool`; on Windows, sign with Authenticode (`SignTool`). See [Apple’s notarization docs](https://developer.apple.com/documentation/security/resolving-common-notarization-issues) and [Microsoft SignTool](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool).
