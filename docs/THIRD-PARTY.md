# Dependencies and distribution

MUD’s own source code and examples use the [MIT License](../LICENSE). You can sell your plugins and keep their source private. Include MUD’s copyright and permission notice with copies or substantial portions of MUD that you distribute. A plugin’s third-party dependencies have their own terms.

Mac builds use ad hoc signatures for local testing. Public distribution may require Developer ID signing and notarization.

The frontend and analysis tools are Rust. [Cargo.lock](../Cargo.lock) records exact revisions and checksums. Run `cargo metadata --locked --format-version 1` to inspect package license declarations.

The compiler uses Naga 31.0.1 (MIT OR Apache-2.0) to validate WGSL and generate Metal and SPIR-V. See the locked dependency list above.

The desktop adapter uses [JUCE](https://github.com/juce-framework/JUCE/tree/677fe413279636cbd764e2a4a1b9a266e390c489) 8.0.18. JUCE offers [commercial and AGPLv3 licensing](https://juce.com/legal/juce-8-licence/). Review the terms for your use and distribution before sharing a binary. See `.tools/JUCE/LICENSE.md` and the bundled SDK notices, including VST3. Apple frameworks and the Apple toolchain have separate terms. The compiler, offline kernel, lab and web player operate independently of JUCE.

[Bootstrap](../scripts/bootstrap.py) pins source and validator archives and verifies SHA-256. [pluginval](https://github.com/Tracktion/pluginval) 1.0.4 is an external QA tool. The [WASI SDK](https://github.com/WebAssembly/wasi-sdk/releases/tag/wasi-sdk-27) builds the WebAssembly player, using the pins in [web/sdk.py](../web/sdk.py). These external source trees and tools are excluded from git. The editor extension uses npm dependencies pinned in its own lockfile.
