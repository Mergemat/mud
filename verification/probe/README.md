# Probe verification

Use a native binary and Python 3. The test defaults to Lumen. Pass `--plugin /path/to/Other.wave` to check a different processor that preserves the test tone.

```sh
export CARGO_TARGET_DIR="$PWD/.tools/batchperf/target"
cargo build --locked --release --bin wave
python3 -B verification/probe/check.py --wave "$CARGO_TARGET_DIR/release/wave"
cargo test --locked --test probe
```

The equivalent single-tone measurement is

```sh
"$CARGO_TARGET_DIR/release/wave" probe examples/Lumen.wave \
  --hz 5100 --db=-1.12 --rate 44100,48000,96000,192000 \
  --window 0.003..0.015,0.5..0.58 --json --full
```

For each rate the script generates a stereo float WAV, renders the complete excitation in 73-frame blocks, compensates latency, then fits a sine, a cosine and a constant directly to the selected dry and wet samples. It reports the maximum absolute gain and wrapped phase differences in both channels. The independent fit allows 0.0002 dB and 0.002 degrees for differences in tone synthesis and sample rounding.

The script also checks exact agreement with eight separate single-window probes and 32 measurements from an eight-tone chord. It times one combined CLI command against eight commands in alternating order over five warm rounds. Times include process startup, DSP, fits, JSON serialization and client JSON decoding. It uses disposable files and a kernel cache under `.tools/batchperf`.

## Reading the results

Window endpoints are seconds from tone onset, rounded independently to sample boundaries. `start_frame` is included and `end_frame` is excluded. Explicit windows replace `--warmup` and `--seconds`. Without windows these retain their usual defaults of 0.25 seconds each. The render covers the entire gap between measurements and continues through the processor's declared latency. A repeating or overlapping interval reuses the same render. Each reported gain describes the fitted carrier over that interval. A changing gain can also contribute to the measured residual.

Up to 16 distinct rates, 16 windows, 64 frequencies and 1,024 total result rows are supported. Each window needs at least eight samples, three tone cycles, enough separation from Nyquist and resolvable simultaneous tones. When frequencies are omitted, window mode keeps only reference tones measurable at every chosen rate and interval. `runs` and the total `faults` count each render once. Individual rows share their run's `faults` and `input_peak`. Window-specific measurements include `peak`, channel gains and phases, and isolated-tone distortion. A fitted window does not describe a separate burst with a different onset, phase or channel balance.
