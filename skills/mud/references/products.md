# MUD products

## Build

Build in the current project with the installed `mud` command. Substitute your entry filename for `Name.mud`.

```sh
mud doctor
mud build Name.mud
mud validate Name.mud --editor
```

Finish the source and view first. Use the same `--out DIRECTORY` for build and validate. The default is `dist/`. Wait for the command to finish before opening its products. For a four-job limit use `mud build Name.mud --jobs 4` and `mud validate Name.mud --jobs 4 --editor`. See `mud search --docs SDK` for storage and dependencies.

## SDK, plugin dependencies and parallel build jobs

`mud doctor --fields sdk,cache,plugin_deps,jobs,next` shows the active paths, readiness and parallelism. The first native build downloads JUCE. macOS also downloads CMake and Ninja and needs Apple’s Command Line Tools. Windows and Linux need CMake 3.22+ and a C++17 toolchain. Run `mud setup` to fetch dependencies early.

MUD shares tools per user. For project-local downloads and compiled kernels set both locations before the first command. Leave existing shared directories in place.

```sh
export MUD_TOOLS_DIR="$PWD/out/sdk" MUD_CACHE="$PWD/out/cache"
export MUD_JOBS=4
mud doctor
```

Build and validate use `--jobs`, then `MUD_JOBS`, then `CMAKE_BUILD_PARALLEL_LEVEL`, then 6. Plain output reports progress on stderr. Use `--json` or `--quiet` for silent progress.

## Project metadata

Set vendor and version in `mud.toml` beside the processor. The plugin header declares the name and four-character code. Check them with `mud inspect Sound.mud --fields name,code,vendor,plugin_version`. For a preset bank see `mud search --docs presets`.

## Plugin version

MUD 0.3.1 and newer read the version from `mud.toml` beside each processor. Each plugin can ship on its own schedule.

```toml
vendor = "My Studio"
version = "1.2.3"
```

Use three numeric components. The maximum is `65535.255.255` and the default is `0.1.0`. Keep the plugin code and parameter IDs stable. Check `mud inspect Sound.mud --fields name,vendor,kind,plugin_version`, then rebuild and validate.

## Desktop targets

`mud build Name.mud` builds a local VST3 and standalone app. macOS adds an ad hoc signed AU. Use `--universal` for both Mac architectures. On Apple Silicon with Rosetta, validate each slice with `--arch arm64` and `--arch x86_64`.

Choose `--target macos-universal`, `windows-x64`, `linux-x64` or `linux-arm64`. For cross-compilation provide `MUD_TOOLCHAINS/<target>.cmake` with the compiler and target SDK. On a Mac with all three cross toolchains, `--all` builds every target locally. Validate on the destination OS.

## CLAP and AAX

Add `--clap` to `mud build Name.mud` for CLAP. Add `--aax` for AAX on macOS or Windows. Both can be combined. These extra formats require testing in their own hosts. AAX distribution needs Avid signing. See [distribution](https://github.com/Mergemat/mud/blob/main/docs/THIRD-PARTY.md).

## Installers and signing

`mud package Sound.mud` builds a versioned installer in `dist/` for the current OS. Add `--clap` to include CLAP. Use `--out DIR` for a separate release directory. An existing installer is never replaced. Use `--json` for its path, SHA-256 and signing status.

- **macOS** creates a universal `.pkg` with separate VST3, AU and app choices. Without credentials the installer is unsigned and its bundles are ad hoc signed. For distribution, install both Developer ID Application and Developer ID Installer identities in Keychain. Set `MUD_DEVELOPER_ID` to their shared suffix, such as `My Studio (AB12345678)`. Run `mud package Sound.mud --sign` to sign locally. To also submit the package to Apple, store credentials with `xcrun notarytool store-credentials`, set `MUD_NOTARY_PROFILE` to that profile name and run `mud package Sound.mud --notarize`. This signs, submits, waits for acceptance, staples the ticket and checks Gatekeeper.
- **Windows x64** creates a setup `.exe` with Inno Setup 6.3+ (`ISCC.exe` on PATH). For Authenticode, put the Windows SDK’s `signtool.exe` on PATH, set `MUD_CERT_SHA1` to a certificate thumbprint in the current user’s Personal store and `MUD_TIMESTAMP_URL` to an RFC 3161 endpoint. `--sign` uses SHA-256 for binaries, setup and uninstaller.
- **Debian and Ubuntu** use `dpkg-deb` for x64 or ARM64. The `.deb` installs into `/usr/lib/vst3`, `/usr/lib/clap` and `/usr/bin`. Sign repository metadata separately.

Use a trusted build machine. Keep private keys in the system store. Only submit for notarization when the publisher requests it. AAX needs separate Avid signing and is excluded.

## GitHub Actions

Run `mud init --ci` at the plugin repository root and commit the workflow to the default branch. From a clean, pushed branch with GitHub CLI authenticated, run `mud ci build Name.mud`. It downloads four verified archives and their reports. Publishing is a separate step in your repository. See [Low Fidelity’s independent plugin releases](https://github.com/Mergemat/low-fidelity/blob/main/.github/workflows/plugins.yml).

## Native validation

On Windows and Linux, `mud validate Name.mud` compares the built VST3 with its kernel. Add `--editor` in a desktop session to reopen the editor and render each WGSL shader with Vulkan.

On macOS, `validate` loads the VST3 and AU bundles in separate local processes. It checks controls, latency, state, bypass and a half-second of stereo audio against the native kernel. Add `--editor` to check that each editor opens, exchanges gestures with its host when interactive, passes bypass and reopens. Add `--capture DIR` to save real native PNGs in a new directory after 6.25 seconds of demo audio. Without the flag the test stays audio-only. For sync effects choose a tempo with `--bpm 96` (default 120). Read `--fields vst3.max_abs,au.max_abs` for the largest sample errors. It does not register components, play audio or operate a DAW. Only validate trusted products. Rebuild when you change the source or view.

## Web validation

On macOS or Linux, run `mud web Name.mud --out Name.html`. Use `mud validate Name.mud --web Name.html` to check the actual embedded WebAssembly against MUD and test latency-compensated bypass. It needs Node.js. Pass the same `--bpm` as `mud web` or omit it in both commands. `--fields max_abs,rms,bypass_max_abs` selects sample errors. The DSP checks run without the editor or a browser. On macOS add `--play` to exercise actual Play, pause, control edits, analyzer delivery, bypass, importing a fresh WAV and restoring the loop in a silent offline WebKit player. Save WAV is checked against a native render on a short fixture. Read `--fields playback.export` for the sample error and bypass check. Use it only for trusted HTML.

## Playback tests

For a playback assertion add `--script check.js --fields playback.script`. Use an expression or async body returning JSON. Throw to fail. Example for a custom canvas editor:

```js
const child = document.querySelector('iframe').contentWindow
const graph = child.document.querySelector('canvas')
if (!graph?.width) throw Error('Missing canvas')
return { width: graph.width, count: child.MUD.params.length }
```

The UI runs with the audio clock held at frame 45,056. Don’t wait for future audio frames inside the test. `--fields playback.script,playback.checkpoint` also returns the aligned input, output and residual RMS at that instant, before the muted monitor. For moving meters see [Timeline](products.md#timeline).

## Timeline

`mud validate Name.mud --web Name.html --timeline test.js --fields playback.script` runs a trusted test in muted WebKit on macOS. In `test.js` change a control or bypass, then advance measured audio.

```js
const wet = await MUDTest.advance(2)
MUDPlayer.setBypass(true)
const dry = await MUDTest.advance(3)
if (dry.rms_dbfs.difference !== null) throw Error('Bypass changed audio')
return [wet.rms_dbfs, dry.rms_dbfs]
```

Each step advances 4,096 samples at 48 kHz. Default one step, 32 total. Keep playback running. Await calls in order. Results include `context_frame`, `end_frame` of the latest editor measurement, `valid_frames`, `bypass` and `rms_dbfs` (input, output, difference, null at silence). Allow time for fades and plugin latency. Read your UI in `document.querySelector('#editor').contentDocument`.

## Player

`mud web Name.mud --out Name.html` bundles a standalone player with DSP, your editor and a demo. Use `--input Bass.wav --input Keys.wav` to add a selector. Each source is a mono or stereo WAV, up to 24 million frames combined. `--bpm 96` sets the simulated tempo. The picker reads local PCM and float WAVs at their original rate. Other formats use browser decoding at 48 kHz. Invalid files leave the previous clip available.

Press Play to listen. Switching recordings stops playback. Bypass keeps the effect running. Volume controls monitoring from mute to 0 dB, initially −12 dB. `Save WAV` exports the current settings. Use `--transport Controls.html` for an entirely custom player strip. See [Transport](products.md#web-player-transport). Test the built file with `mud validate Name.mud --web Name.html --play`, adding the same `--bpm` if used.

## Web player transport

`mud web Name.mud --transport Controls.html --out Name.html` replaces the playback strip with your own trusted, self-contained HTML. It leaves your plug-in view alone. `mud new Controls.html --transport` writes a complete example. Minimal version below.

```html
<button disabled>Play</button>
<button>Save WAV</button>
<script>
const p = parent.MUDPlayer
const [play, save] = document.querySelectorAll("button")
play.onclick = p.toggle
save.onclick = p.download
p.subscribe(s => {
  play.textContent = s.playing ? "Pause" : "Play"
  play.disabled = !s.ready || s.busy
  save.disabled = play.disabled || s.rendering
})
p.resize(48)
</script>
```

`p.loops` has the labels. `p.select(i)` loads a loop. `p.open()` opens a picker. `p.openFile(file)` loads a File. Drop works by default. For exact playback behavior see [Player state](products.md#player-state). For Save WAV see [Save WAV](products.md#save-wav).

## Player state

In a transport `p = parent.MUDPlayer`. `p.subscribe(fn)` calls back immediately and on changes. Keep its return value for cleanup. Animate a playhead from `p.state.time` in `requestAnimationFrame` while playing. Subscriptions alone do not tick. Time and duration use seconds, rate is source Hz and bpm may be null. There is no seek method.

- Await `p.toggle()`, `p.select(i)` or `p.openFile(file)` when ready and idle. Check `p.state.status` for errors. A new clip stops and rewinds. `index` starts at 0 or is −1 for a local file.
- `p.setGain(db)` takes −60 (mute) through 0 dB in whole steps, initially −12. `p.setBypass(true)` fades to delay-aligned dry over 8 ms. DSP stays live. Export ignores monitor gain.
- `p.resize(px)` sets the transport height (initially 96 CSS pixels). Put visuals in your view. Use [Timeline](products.md#timeline) to test.

## Save WAV

The stock player renders from reset with latency removed and source length preserved. Bypass exports the original samples. Monitor gain, listening clamp and play position have no effect. Stereo float32 can exceed 0 dBFS. PCM and float WAVs keep their rate (8–192 kHz). Other decoded formats use 48 kHz. Use mono or stereo sources up to 24 million frames.

In a transport, call `parent.MUDPlayer.download()` on click or `await parent.MUDPlayer.render()` for a Blob. For echoes pass `{tail: 12, trimTail: -90}` to either. Round tail seconds to the nearest frame (half up) before checking the cap. The tail must add at least one frame. Trim finds the last sample above −90 dBFS in either channel. It keeps up to another 250 ms. Omit `trimTail` for fixed length.

CLI equivalent `mud render Name.mud --input loop.wav --align --tail 12 --trim-tail -90 --out wet.wav`. Match `--set` and `--bpm`.

## Rehearse

`mud rehearse Name.mud --build --capture out/take --at 0.5 --duration 1 --movie out/demo.mov` records the native Mac VST3 in a private host. Use fresh paths. Omit --build for an unchanged build. Omit --movie and --duration for one PNG. Read 000000.png and manifest.json with control bounds, text, time and state. Check audio.wav for sequences. Use --input file.wav or --signal sine --hz 750, --size 760x390, --set mix=0.5 and --fps 30.

Use --script events.json. Times are seconds. Example for a mix control

```json
[{"at":0.1,"type":"drag","target":"mix","dy":-30,"duration":0.2},
 {"at":0.4,"type":"set","id":"mix","value":0.5},
 {"at":0.4,"type":"expect","id":"mix","value":0.5}]
```

Repeat with --baseline out/take --capture out/next. A mismatch saves difference.png. Use `mud validate Name.mud --editor` for both AU and VST3.

## Portable

`mud portable Name.mud --out out/project` creates a CMake project for VST3 and standalone. Use a fresh directory. Run the commands printed in the exported README with a local JUCE 8 source path. Windows and Linux use Vulkan for WGSL and require a Vulkan SDK and driver. Set `MUD_JUCE_DIR` to use your own JUCE checkout for local builds.

## Verify the deliverable

Check `mud doctor --fields sdk,cache,plugin_deps,jobs,next` before setup. To isolate a project, set `MUD_TOOLS_DIR="$PWD/out/sdk"` and `MUD_CACHE="$PWD/out/cache"` in the environment first. Leave shared tools in place. Set `MUD_JOBS` or use `--jobs` on build and validate to limit compilers.

Use `mud setup` to fetch dependencies early. Finish the source and editor before `mud build Sound.mud`. Wait for the command result before inspecting products or starting `mud validate Sound.mud --editor`. Plain commands report progress on stderr. Use native MUDX and WGSL for portable projects.

| Host | Local products | Check |
| --- | --- | --- |
| macOS, Apple Silicon or Intel | AU, VST3, app | Audio, state, bypass, gestures, editor reopening |
| Windows x64 | VST3, standalone | Audio, latency, editor reopening, Vulkan shaders |
| Linux x64 or ARM64 | VST3, standalone | Audio, latency, editor reopening, Vulkan shaders |

On Mac use `--universal` for both architectures. Local `--target` builds require the target SDK. `--all` requires a Mac with all three cross toolchains. For requested GitHub Actions builds use `mud ci build Sound.mud` from a clean, pushed project with the workflow enabled. For an installer use `mud package Sound.mud`. See `mud search --docs signing` for publisher credentials and notarization.

For a DAW build on macOS, run from the project directory. Use a fresh capture directory on every pass.

```sh
mud build Sound.mud
mud validate Sound.mud --editor --capture out/native
mud rehearse Sound.mud --capture out/motion --at 0.3 --duration 1 --fps 60
```

Build again after changing DSP, view or assets. Inspect both native captures. Check audio error, bypass, state recall, opening, gesture and reopening results. Investigate a skipped gesture on an interactive editor. A packaged host check does not establish behavior in a particular DAW. Only claim direct DAW verification if you ran it there.

For a repeatable gesture on the effect starter, save this array as `actions.json` and add `--script actions.json` to the rehearsal command. Target the bound parameter ID. Use absolute seconds and keep all actions inside the recording. The first assertion checks the actual drag. The second checks a host edit.

```json
[
  {"type":"drag","target":"amount","at":0.4,"dy":45,"duration":0.25},
  {"type":"expect","id":"amount","at":0.7,"value":0.75},
  {"type":"set","id":"amount","at":0.8,"value":0.5},
  {"type":"expect","id":"amount","at":0.9,"value":0.5}
]
```

Inspect frames before, during and after the drag. Listen to `audio.wav`. For instruments include note-on and note-off in the same sequence. For an existing visual baseline use `--baseline` on a deterministic replay. Inspect discrepancies before changing tolerances.

For a requested browser player on macOS or Linux, build with `mud web Sound.mud --out out/play.html` and check `mud validate Sound.mud --web out/play.html` with Node.js. On Mac add `--play` to exercise the player. Match tempo at build and validation.
