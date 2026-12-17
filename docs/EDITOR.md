# Editing MUD

MUD ships a standard I/O language server and a desktop VS Code extension. Both use the same compiler as `mud check`. The server requires Python 3.9 or later on the MUD host and uses only the standard library. Run the commands below from the repository root.

## Try it in VS Code

Install VS Code 1.82 or later, its `code` command, and Node.js with npm. Build the CLI once, install the extension's locked runtime dependencies and open a test window.

```sh
./mud --help
npm ci --prefix editors/vscode --omit=dev --ignore-scripts
code --new-window --extensionDevelopmentPath="$PWD/editors/vscode" "$PWD/examples/Trim.mud"
```

In the development window the extension finds this checkout's `mud` launcher automatically. Open a `.mud` file in a workspace you trust. In [Restricted Mode](https://code.visualstudio.com/api/extension-guides/workspace-trust), the TextMate grammar and language configuration are available and the MUD executable stays stopped.

In [Trim.mud](../examples/Trim.mud), hover over `trim` in `gain(trim)` to see the default, range and smoothing time. Use **Go to Definition** to jump to the parameter, or **Find All References** to see its uses. Replace `trim` in the call with `1Hz` to see the compiler's `UNIT_MISMATCH` in Problems. Undo the edit to clear the diagnostic. Try completion inside `process`, or open the Outline to see the plugin's declarations.

Open [Parallax.mud](../examples/Parallax.mud) and use **Go to Definition** on a quoted `include` or `view` path. Identifiers in the processor can jump to declarations in the model. **Go to Symbol in Workspace** searches the active plugins and their included files.

## Native views

Open `Sound.mud` to activate the compiler for its project. The extension
registers `.mudx` as a separate language and reuses JSX syntax coloring.
Saving a view, imported module, stylesheet or shader refreshes diagnostics
for the open processor. Fix diagnostics in the file named by the compiler.
Use `mud guide imports` for shared components. Editor source errors use the
last saved version. DSP completions and symbol navigation apply to `.mud`.

## Sync an echo to the host

In a new plugin, request completion inside its braces and choose `beatDelay`. Tab through the buffer name, the echo name and the mix. Both uses of the buffer follow the name you type. Save this example as `Clock.mud`.

```mud
plugin Clock "Wclk" {
    buffer delayLine = 2s;
    tail 2s;
    process {
        let echo = read(delayLine, min(beat, 2s));
        write(delayLine, input);
        output = lerp(input, echo, 0.35);
    }
}
```

These read-only inputs are available in `process`, `spectral` and pure functions. Hover over any input for its type and units.

| Input | Type | When the host supplies tempo | Fallback |
| --- | --- | --- | --- |
| `bpm` | `Float` | Quarter notes per minute | 120 |
| `beat` | `ms` | Duration of a quarter note | 500ms |
| `hasTempo` | `Bool` | `true` | `false` |

An explicit `--bpm 120` and the fallback both give a 500ms beat. Only the explicit setting makes `hasTempo` true in an offline render. Existing declarations named `beat`, `bpm` or `hasTempo` keep their meaning. Use different names for new declarations so the host values stay accessible.

```sh
./mud render Clock.mud --signal impulse --seconds 1 --rate 48000 --bpm 90 --out Clock.wav
```

At 90 BPM the echo lands about 667ms after the input. For an eighth note, change `beat` to `beat * 0.5`. The two-second buffer caps the delay at very slow tempos.

### Hear the echo in isolation

In `Clock.mud`, change `let echo` to `observe echo`. Keep the same assignment and the final `lerp`. An observation introduces a read-only local after its initializer, so the mix can still use `echo`. Hover over the name for the matching tap option, or use **Go to Definition** to return to the observation. This command renders the delay tap before the wet and dry signals are mixed.

```sh
./mud render Clock.mud --signal impulse --seconds 1 --rate 48000 --bpm 90 --tap echo --out Echo.wav
```

## Oversample a process block

Choose `oversampledDrive` inside an empty plugin for a soft clipper. To add oversampling to an existing sample processor, choose `oversample` at plugin scope and pick a power of two up to 32. Use `qualityDrive` for a host-selectable quality menu. Omitting the declaration keeps the host rate.

```mud
plugin Drive "Wdrv" {
    oversample 2;
    process {
        output = tanh(input * 2);
    }
}
```

Oversampling can reduce aliasing from nonlinear operations and increases CPU use. It applies to the entire `process` block. At a 48 kHz host rate, `samplerate` reads 96 kHz at 2× and 192 kHz at 4×, including inside helpers. `beat` keeps its duration in milliseconds. Hover over `oversample` or the plugin name for the compiler-reported latency in host samples.

Use one `oversample` declaration per plugin. The editor hides it for `spectral` processors. The total buffer duration per channel multiplied by the factor must fit within 120 seconds. At 4× this leaves a combined 30 seconds for buffers.

## Edit a spectral processor

After an FFT size the `spread` completion shows how much scheduling latency that size adds. Hover the declaration to see the actual bin count, hop size and total latency from the checked program.

In an empty plugin, choose the `spectral` completion. A snippet-capable editor inserts a unity mask and opens a size picker. You can also request completion after typing `spectral ` to see the seven powers of two from 128 through 8192. The following processor attenuates the bins nearest 1 kHz.

```mud
plugin Dip "Wdip" {
    spectral 2048 {
        mask = select(abs(frequency - 1000Hz) < resolution, 0.25, 1);
    }
}
```

Hover over `spectral` in a valid plugin to see the compiler-reported latency. At size 2048 each channel has 1025 bins from DC through Nyquist, the Hann window advances by 512 samples, and the plugin reports 2048 samples of latency. Each plugin has one `process` or `spectral` block.

| What you want | What to type |
| --- | --- |
| Bin position and timing | `bin` is a Float index. `frequency` and `resolution` are in Hz. `hop` is the frame interval in ms. |
| Input values | `magnitude`, `real`, `imag` or the opposite channel's `otherMagnitude`, `otherReal`, `otherImag` |
| A different input bin | `binMag`, `binReal`, `binImag`, `otherBinMag`, `otherBinReal`, `otherBinImag` take an absolute Float index. Fractional indices interpolate linearly and clamp at either end. For a half-bin offset, use `binMag(bin + 0.5)`. |
| Phase in radians | `atan2(imag, real)` |
| Persistent memory | Declare `state level = 0;` before the block. Each channel and bin keeps its own value between frames. The limit is 64 state declarations. |
| Output | Set one linear `mask` or assign both `realOut` and `imagOut`. Choosing one complex component inserts its partner when needed. |

Try [Lumen](../examples/Lumen.mud) for an example with per-bin history. In [its processor](../examples/lumen/Processor.mud), hover over `reduction` to see its type and dependencies, then follow `sensitivity` to [the controls](../examples/lumen/Model.mud). Completion in the spectral block omits time-domain inputs, delay buffers, oscillators and sample taps. Names such as `frequency` remain available for your own declarations in sample processors.

### Read both channels in a helper

Use **Go to Definition** on `linked` in Lumen. The helper compares both input channels at the same bin index, so both channels can use the same gain. Hover over `linked` to see the two reads the compiler found.

```mud
plugin Linked "Wlnk" {
    param threshold: Float = 0.2 in 0..1 smooth 10ms;
    fn linked(k: Float) -> Float {
        return max(binMag(k), otherBinMag(k));
    }
    spectral 2048 {
        mask = select(linked(bin) > threshold, 0.5, 1);
    }
}
```

In a spectral plugin, a pure function can read `channel`, the bin values and timing in the table, and all six indexed reads. The input spectra are immutable. Use `let` and `return` in the helper, pass parameters and state as arguments, and assign outputs in the spectral block. Arguments and local bindings can shadow spectral inputs. In `let real = real * 0.5;` the right side reads the original bin. Later uses of `real` refer to the local binding.

The language server follows includes to decide which helpers have access to spectra. With semantic highlighting enabled, the editor can color the built-in reads separately from local names. Open the plugin entry file to give a standalone helper its context.

## Install a local VSIX

A packaged extension includes the language client and grammar. It needs a separate MUD checkout or toolchain with its Python server. Use Node.js 22 or later to package it locally after the npm step above.

```sh
mkdir -p .tools/editor
(
  cd editors/vscode
  npx --yes @vscode/vsce@4.1.1 package --allow-missing-repository --skip-license \
    --out ../../.tools/editor/mud-language-0.1.0.vsix
)
code --install-extension "$PWD/.tools/editor/mud-language-0.1.0.vsix"
```

For an installed extension, put `mud` on the extension host's PATH or set **MUD › Executable** in user settings. Use the actual absolute path from `echo "$PWD/mud"` and omit arguments. The extension invokes the executable directly with `lsp`.

```json
{
  "mud.executable": "/absolute/path/to/mud/mud"
}
```

Changing this setting restarts the client. After rebuilding the CLI, run **MUD: Restart Language Server** from the Command Palette. If startup fails, check **Output → MUD**, verify `python3 --version` and run `./mud check examples/Trim.mud` from the checkout. In a remote VS Code session the toolchain must be accessible on the extension host.

## Other editors

Register file extension `.mud` with language ID `mud`. Start the server over stdio using an argument vector like `["/absolute/path/to/mud/mud", "lsp"]`. Configure a workspace folder for include discovery. You can also launch Python directly with an already built binary.

```sh
MUD_BIN="$PWD/target/release/mud" python3 editors/lsp.py
```

The client exchanges UTF-8 JSON-RPC messages framed by `Content-Length`. Positions and incremental edit ranges use UTF-16 code units. The server also accepts full text changes. It supports push diagnostics, completion with optional argument snippets, Markdown or plain-text hover, document and workspace symbols, definitions and references. Request `textDocument/semanticTokens/full` for tempo inputs, spectral inputs and indexed reads. Clients may send `workspace/didChangeWatchedFiles` events for `.mud` and `.html` files. The VS Code client supplies these events.

## Project scope and diagnostics

- Each server reuses a single `mud serve` process. It sends newline-delimited `inspect` requests, coalesces rapid edits and discards out-of-date results. The compiler reports the first error per plugin. Fix it to reveal the next error. A successful check adds inferred types, parameter metadata and direct dependencies to the source index.
- Navigation and completions also work while a file is incomplete. The index distinguishes function arguments, local bindings and plugin declarations, and skips names in comments and strings. During an error or service outage this information is approximate. A `SERVICE` warning means the compiler connection failed. The next check tries to start it again.
- Open a plugin entry file to choose a context for a fragment. When a fragment opens first, the server searches nearby `.mud` files up to the workspace boundary, with limits of eight directory levels and 64 candidates. An unmatched fragment has local navigation only. Workspace search covers open projects and their transitive includes. For a fragment shared between several open plugins, navigation uses the first matching project.
- File-backed plugins resolve relative paths from their source files. Untitled documents support self-contained plugins. The server sends unsaved root text with its path when needed. For edits in an included file it expands fragments in memory and maps diagnostics back to their original locations. It never writes the edited sources. Malformed or repeated includes and projects near compiler limits can behave differently during expansion. Save the files and run `./mud check path/to/Plugin.mud` for a definitive check.

## Regression tests

Run the isolated protocol suite without a compiler, then run the same client against the repository's real `mud lsp` launcher.

```sh
python3 -B editors/tests/test_lsp.py
python3 -B editors/tests/test_lsp.py --live
```

Set `MUD_BIN` to an absolute executable path to select a different CLI for `--live`. The isolated suite launches a disposable test peer to exercise cancellation, stale replies and compiler failures. The live suite adds compiler-specific checks. Each mode skips cases reserved for the other. Temporary projects are created under `.tools/editor` and removed after each test.

To measure the language server embedded in a release build, run the benchmark separately.

```sh
mkdir -p .tools/editor
env -u MUD_ROOT MUD_BIN="$PWD/target/release/mud" python3 -B editors/tests/test_lsp.py --bench \
  > .tools/editor/lsp-bench.json
```

The benchmark opens Lumen, waits for compiler diagnostics, then discards four warmups and measures 100 sequential round trips per method. Each measurement includes client JSON encoding, standard I/O, server handling and client decoding. It validates every reply. The JSON reports median and nearest-rank p95 milliseconds for semantic tokens, helper hover, helper completion and cross-file definition. Startup, edits, rechecking and VS Code rendering are outside the timing window.

The grammar test uses TextMate and Oniguruma as development dependencies. The VSIX excludes both.

```sh
npm ci --prefix editors/vscode --include=dev --ignore-scripts
npm test --prefix editors/vscode
```

With either npm installation, run the [VS Code extension host tests](https://code.visualstudio.com/api/working-with-extensions/testing-extension) in a separate empty test profile. This command disables workspace trust checks only for that isolated test window.

```sh
code --new-window --wait --disable-extensions --disable-workspace-trust \
  --user-data-dir="$PWD/.tools/editor/vscode-test-profile" \
  --extensions-dir="$PWD/.tools/editor/vscode-test-extensions" \
  --extensionDevelopmentPath="$PWD/editors/vscode" \
  --extensionTestsPath="$PWD/editors/tests/vscode.js"
```

The smoke test checks file activation, compiler-backed hover, completion, definitions, references, the outline, unsaved errors and fixes, and recovery after restart. It switches a processor to spectral mode and checks latency, bin-read snippets and FFT size diagnostics. When run in an untrusted workspace with trust checks enabled, it instead verifies that opening a MUD document activates the extension without providing language-server hover.
