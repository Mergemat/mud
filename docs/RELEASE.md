# MUD 0.1 for Apple Silicon

Build the kits locally on macOS. Git tracks their sources and measured
reports. The release scripts put generated archives in `dist/`.

The [MUD site build](../site/README.md) produces a local CLI kit in
`dist/site/` without requiring the full release pipeline. The studio
archive, listening page and published measurement tables below describe
the release workflow. Historical reports and pre-rename Wave archives
identify the binaries tested at the time. They do not certify a later build.

## Pick an entry point

| File | Contents |
| --- | --- |
| `MUD-CLI.zip` | The installed command, public reference, authoring skill and VSIX |
| `MUD-Studio.zip` | The CLI kit, sources, editable examples, VST3 and AUv2 bundles, standalone apps, five web players, recordings, analysis plots and listening page |
| `MUD-source.zip` | A Git snapshot of the language, runtime, editors, documentation, verification harnesses and reports |
| `SHA256SUMS` | SHA-256 of the three adjacent archives |

Both binary archives expand to `MUD/`. Extract them into different
folders. Check `shasum -a 256 -c SHA256SUMS` alongside the three archives
or from inside either expanded kit. Checksums detect changes to files.
The executable and apps are signed ad hoc. They have no Developer ID
identity or notarization. Review [distribution requirements](THIRD-PARTY.md)
before sharing a product. Use trusted source and local views.

### Listen

In the full kit, open `MUD/Listen.html`. Keep `Listen.audio.js` and the
named folders beside it. The page loads recordings on the first play
gesture. Switch among Dry, Matched and Difference without losing your
position. Matched applies a constant gain for the whole recording.
Difference is the aligned, unadjusted wet signal minus dry. Trace should
be silent in that mode. The readings and plots refer to the original
wet recording. See [measurement conventions](ANALYSIS.md).

A named player like `Lumen.html` is a single portable file. Load a WAV,
try the controls and save the processed audio. Each player has its own
embedded recording and DSP. The export uses the processor settings.
Monitor volume only affects playback. See [Web Audio](WEB.md).

### Write a plugin

With the CLI kit, run the first line from the expanded `MUD/` folder.
Use any new working directory for your own project. A prepared installation
can skip the PATH change. Agents need the link to `share/doc/mud/SKILL.md`
and the sound you want. The [skill](../guide/SKILL.md) uses the same public
interface as a human author.

```sh
export PATH="$PWD/bin:$PATH"
mud doctor
mud guide syntax
mkdir MyProject && cd MyProject
mud new MyEffect.mud
mud check MyEffect.mud
mud test MyEffect.mud
mud audition MyEffect.mud
```

Edit the process block. Use `mud new View.html` for bare controls and
add `view "View.html";` inside the plugin. See [the bridge](CONTRACT.md#editor-bridge)
for full-rate audio, calibrated spectra and automation. Install
`mud-language-0.1.0.vsix` with **Extensions: Install from VSIX** in
VS Code. Set **MUD › Executable** if needed. The [editor guide](EDITOR.md)
and [MCP guide](MCP.md) cover other integrations.

### Build products

Install Xcode Command Line Tools for the native compiler. The build helpers,
MCP and language server use Python 3.9+. Use a recent Node.js with WebAssembly
for web validation. Run `mud setup` if `mud doctor` reports missing plugin
dependencies. Setup and the first web build need internet access. The
installed command caches build tools in `~/Library/Caches/mud-lang/sdk`.
`MUD_TOOLS_DIR` chooses another SDK directory. `MUD_CACHE` controls the
compiled kernel cache separately.

```sh
mud build MyEffect.mud
mud validate MyEffect.mud --editor
mud web MyEffect.mud --out MyEffect.html
mud validate MyEffect.mud --web MyEffect.html --play
mud snapshot MyEffect.html --canvas --sizes 390x690,568x320,900x560
```

Builds produce local bundles under `dist/`. They leave system plugin
folders alone. The validator loads its own copy of the AU in its process.
The full kit stores the examples under `Plugins/`. To verify one, run
`mud validate examples/Lumen.mud --out Plugins --editor` from that kit.
Use `--bpm 96` when checking the packaged Pulse player.

## What was measured

The [release audit](../reports/validation.json) ties product hashes to the
CLI. The [relocation check](../reports/relocation.json) covers both extracted
kits in new directories with spaces, a fresh SDK, a source rebuild and
audio comparison. Per-run build IDs and signatures can change. In the
recorded rebuild, the Mach-O bytes outside the UUID and signature matched.
The aligned ten-second Lumen recording was byte-identical across all
480,000 stereo frames.

| Check | Result |
| --- | --- |
| Product validation | Five VST3, five AUv2 and five standalone bundles passed signature checks. Both plugin formats passed pluginval at strictness 10. All five AUs passed auval. |
| [Native hosts](../verification/host/README.md) | 424 comparisons across local and registered hosts. Largest absolute sample error 1.19 × 10⁻⁷. |
| [Web players](WEB.md) | Maximum error 8.94 × 10⁻⁸ on the five release validation inputs. Saved files agreed within 5.96 × 10⁻⁸. Bypass was exact. |
| [Listening page](../reports/listen.json) | WebKit and Chromium rendered all 15 routes offline. Each engine checked 61,440 samples against WAV references. |
| [Independent references](../reports/correctness.json) | 43 numerical tests, 18 spectral tests, 162 oversampling renders and 1,494 incremental transform scenarios. |
| [Layout](UI-TESTS.md) | Six player sizes per product, 487 control checks and 359 canvas labels. |

These are bounded fixtures. The broader [web suite](WEB.md) exercises
different inputs and tolerances. Read [performance](BENCH.md) for the
single missed deadline in the individual DSP matrix,
[the multitrack test](../verification/host/CHAIN.md) for overload at
192 kHz with small buffers and [host timing](../verification/host/EDITORS.md) for wake-up delays with
editors open. The [author trials](AGENTS.md) and [context audit](CONTEXT.md)
separate individual CLI replies from the cost of producing a complete effect.

The supported scope is mono and stereo effects. Other native platforms,
MIDI instruments and multichannel buses are outside this build. Verification
uses test hosts, validators and browser engines. It does not certify a
particular DAW, device driver, physical audio interface or screen reader.

## Reproduce from source

Run the following from the checkout root with stable Rust, the Apple
command line tools, Node.js and Python. For the scientific packages use
`uv` with Python 3.12 or make a compatible Python available as `python3`.
The checkout uses `.tools/`. Its launcher can build the CLI automatically.
The separate installation step below writes an executable and the guide
under `~/.local` by default. Choose `--prefix` for a different destination.

```sh
python3 -B scripts/bootstrap.py --qa
cargo build --release --locked
cargo test --locked
.tools/py/bin/python -B verification/correctness.py > correctness.json
python3 -B scripts/install.py --built
python3 -B web/test.py --browser
```

For path-independent debug strings in a release build, use this Cargo
command instead of the ordinary release build above, from a path without
spaces. [The relocation test](../verification/relocate.py) uses encoded
Rust flags to support spaces as well.

```sh
RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/mud -C strip=symbols" cargo build --release --locked
```

### Local release gates

The release recorder builds into `dist/` and retains full logs in
`out/validation/`. Start in a fresh checkout with the QA tools installed.
It refuses to replace an existing audition directory. It temporarily
registers each example AU for the current account for auval, pluginval
and host checks. [The AU helper](../scripts/check-au.py) checks the
destination and cleans up the matching test component. Omit `--record`
to audit existing artifacts without registering anything.

```sh
python3 -B verification/release.py --mud "$PWD/target/release/mud" --record > validation.json
```

To check the packaged artifacts in the release workspace, run the
following after `web/test.py --browser` has installed the QA browsers.

```sh
python3 -B verification/relocate.py --setup --compile > relocation.json
```

The default relocation test reuses provisioned tools. `--setup` uses a
new SDK directory. `--compile` also rebuilds from the archive using an
already populated offline Cargo cache and compares the WAV byte for byte.

[The page builder](../verification/listen/build.py) checks that the
installed binary under `dist/MUD/`, recorded validation, benchmarks,
agent rebuilds and context measurements describe the same CLI. The
[bundler](../verification/bundle.py) also requires a clean tracked
checkout, the VSIX and the recorded local products. For a matching release
workspace, run these commands.

```sh
python3 -B verification/listen/build.py
node verification/listen/check.cjs
python3 -B verification/bundle.py
(cd dist && shasum -a 256 -c SHA256SUMS)
```

A fresh source build can produce a new hash. Keep the recorded results
with the executable they measured. The editable sources and individual
players work independently of the release data.
