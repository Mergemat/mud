# Wave DSP for VS Code

Open a `.wave` file to activate syntax highlighting. In a trusted workspace, Wave also provides compiler diagnostics, completions, hover details, an outline, workspace symbols, definitions and references.

Install the Wave toolchain separately and make sure `python3` is available. Set **Wave › Executable** to the absolute path of the Wave launcher, or put `wave` on the extension host's PATH. Leave off the `lsp` argument. The extension supplies it.

Try hovering over a parameter to see its range and smoothing time. Use **Go to Definition** on an identifier, an include path or a custom view path. Open the plugin entry file to select the context for a shared fragment.

Inside an empty plugin, choose `beatDelay` for a quarter-note echo or `oversampledDrive` for soft clipping. Use `qualityDrive` for a host quality menu or `oversample` for a fixed rate through 32×. Hover over the declaration to see the latency. To test the delay at 90 BPM, add `--bpm 90` to `wave render`. Both processing modes and pure functions can read `bpm`, `beat` and `hasTempo`.

Use `observe wet = tanh(input);` to name a signal, then read it in `output = wet;`. Hover over `wet` for the `--tap wet` option that renders the signal separately.

Choose the `spectral` completion inside a plugin for a working FFT block. The size picker offers powers of two from 128 to 8192. Hover over the block to see its latency. Inside the block, try `binMag(bin + 0.5)`, `atan2(imag, real)` or the paired `realOut` and `imagOut` completion. The Lumen example uses per-bin state across successive frames.

Try **Go to Definition** on a call to `linked` in Lumen. The helper reads the two input spectra with `binMag` and `otherBinMag`. In a spectral plugin, completion and semantic highlighting recognize these reads across includes. Pass parameters and state to helpers as arguments.

After updating Wave, run **Wave: Restart Language Server**. The **Wave** output channel shows launch and service errors. Restricted Mode keeps syntax highlighting available and leaves the executable stopped.
