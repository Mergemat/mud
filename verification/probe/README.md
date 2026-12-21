# Probe verification

Use a native binary and Python 3. The test defaults to BandCut. Pass `--plugin /path/to/Other.mud` to check a different processor that preserves the test tone.

```sh
export CARGO_TARGET_DIR="$PWD/.tools/batchperf/target"
cargo build --locked --release --bin mud
python3 -B verification/probe/check.py --mud "$CARGO_TARGET_DIR/release/mud"
cargo test --locked --test probe
```

The equivalent single-tone measurement is

```sh
"$CARGO_TARGET_DIR/release/mud" probe tests/plugins/BandCut.mud \
  --hz 5100 --db=-1.12 --rate 44100,48000,96000,192000 \
  --window 0.003..0.015,0.5..0.58 --json --full
```

For each rate the script generates a stereo float WAV, renders the complete excitation in 73-frame blocks, compensates latency, then fits a sine, a cosine and a constant directly to the selected dry and wet samples. It reports the maximum absolute gain and wrapped phase differences in both channels. The independent fit allows 0.0002 dB and 0.002 degrees for differences in tone synthesis and sample rounding.

The script also checks exact agreement with eight separate single-window probes and 32 measurements from an eight-tone chord. It times one combined CLI command against eight commands in alternating order over five warm rounds. Times include process startup, DSP, fits, JSON serialization and client JSON decoding. It uses disposable files and a kernel cache under `.tools/batchperf`.

## Reading the results

Window endpoints are seconds from tone onset, rounded independently to sample boundaries. `start_frame` is included and `end_frame` is excluded. Explicit windows replace `--warmup` and `--seconds`. Without windows these retain their usual defaults of 0.25 seconds each. The render covers the entire gap between measurements and continues through the processor's declared latency. A repeating or overlapping interval reuses the same render. Each reported gain describes the fitted carrier over that interval. A changing gain can also contribute to the measured residual.

Up to 16 distinct rates, 16 windows, 64 frequencies and 1,024 total result rows are supported. Each window needs at least eight samples, three tone cycles, enough separation from Nyquist and resolvable simultaneous tones. When frequencies are omitted, window mode keeps only reference tones measurable at every chosen rate and interval. `runs` and the total `faults` count each render once. Individual rows share their run's `faults` and `input_peak`. Window-specific measurements include `peak`, channel gains and phases, and isolated-tone distortion. A fitted window does not describe a separate burst with a different onset, phase or channel balance.

## Compare the live numbers with an independent FFT

On macOS with Python, NumPy and SciPy installed, run

```sh
python3 verification/probe/display.py --mud mud > reports/display.json
```

The [recorded run](../../reports/display.json) checks Lumen at 44.1, 48,
96 and 192 kHz. It probes 600 Hz, 3.2 kHz and 16 kHz together. It then
renders a second signal with a phase difference in the middle and
opposite polarities at both extremes. A mono sum would erase both references.
For the WAV, project the interval from 0.4 through 0.5 seconds onto
the three complex sinusoids. Compare that gain with the steady probe.
For the screen, replay the first half second in WebKit and hover the
actual plot at each tone, ending at 3.2 kHz.

The readout must select the closest analysis bin and round its frequency
to 0.1 Hz. Check input, output, change and peak reduction against a
4096-sample NumPy FFT of the same instant in the complete recording.
The tolerance is 0.051 dB, allowing for rounding to one decimal place
and floating-point arithmetic. The largest difference was 0.047 dB.
PNG captures and aligned audio are left in `out/validation/display`.
