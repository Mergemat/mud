# Dependencies and distribution

MUD’s own source code and examples use the [MIT License](../LICENSE). You can sell your plugins and keep their source private. Include MUD’s copyright and permission notice with copies or substantial portions of MUD that you distribute. A plugin’s third-party dependencies have their own terms.

Use [mud package](../skills/mud/references/products.md#installers-and-signing) for native installers, Developer ID signing, Apple notarization and Windows Authenticode. See [Apple’s signing requirements](https://developer.apple.com/documentation/security/resolving-common-notarization-issues) and [Microsoft SignTool](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool).

Mac builds use ad hoc signatures for local testing. To create a signed DMG on macOS, configure a Developer ID Application identity and a [notarytool keychain profile](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow). Run the following from the MUD checkout with your plugin paths. This uploads a copy to Apple for notarization and staples the accepted ticket to the disk image. Keep the signed original bundles inside that image.

```sh
scripts/notarize.sh "Developer ID Application: My Studio (TEAMID)" mud-profile Echo.dmg \
    dist/Echo.vst3 dist/Echo.component dist/Echo.app
```

`mud build --clap` downloads pinned [clap-juce-extensions](https://github.com/free-audio/clap-juce-extensions/tree/cacbc07d54a86f35c2c4430ab37cdb57b6b746da), [CLAP](https://github.com/free-audio/clap) and [clap-helpers](https://github.com/free-audio/clap-helpers). Retain their license notices. `--aax` uses the AAX SDK bundled with JUCE. Review [Avid’s SDK and signing requirements](https://developer.avid.com/aax) before distributing or loading in production Pro Tools. The DMG script excludes AAX.

The frontend and analysis tools are Rust. [Cargo.lock](../Cargo.lock) records exact revisions and checksums. Run `cargo metadata --locked --format-version 1` to inspect package license declarations.

The compiler uses Naga 31.0.1 (MIT OR Apache-2.0) to validate WGSL and generate Metal and SPIR-V. See the locked dependency list above.

The desktop adapter uses [JUCE](https://github.com/juce-framework/JUCE/tree/677fe413279636cbd764e2a4a1b9a266e390c489) 8.0.18. JUCE offers [commercial and AGPLv3 licensing](https://juce.com/legal/juce-8-licence/). Review the terms for your use and distribution before sharing a binary. See `.tools/JUCE/LICENSE.md` and the bundled SDK notices, including VST3. Apple frameworks and the Apple toolchain have separate terms. The compiler, offline kernel, lab and web player operate independently of JUCE.

The [toolchain manager](../src/toolchain.rs) verifies pinned SHA-256 digests for JUCE, CMake, Ninja and WASI SDK. [pluginval](https://github.com/Tracktion/pluginval) 1.0.4 is an external QA tool. The [WASI SDK](https://github.com/WebAssembly/wasi-sdk/releases/tag/wasi-sdk-27) builds the WebAssembly player. These external source trees and tools are excluded from git. The editor extension uses npm dependencies pinned in its own lockfile.
