# MUD audio

Use `mud analyze take.wav` for levels, `mud analyze spectrum take.wav` for frequencies and `mud render audition Sound.mud` for A/B listening.

## Custom checks

Save this gain check as `Checks.mud` in a starter effect project. Both metrics use one render.

```mud
measure {
    let dry = sine(440Hz, 1s, 0.25);
    let wet = dry |> render(64) |> slice(500ms, 1s);
    let s = wet |> stats;
    let before = dry |> slice(500ms, 1s) |> samples |> rms;
    report peak = s.peak;
    report gain_db = s.rms / before |> db;
}
```

```sh
mud check Checks.mud
mud analyze Checks.mud --plugin Sound.mud --set amount=0.5 --expect metrics.gain_db.mean=-6.03..-6.01
```

Expect about −6.02 dB with the gain control from `mud init` or the FFT gain in `mud lang`. Change the control and expectation for your processor. Each `render` starts fresh and compensates declared latency. Render through a transition before slicing it.

For recordings, supply `--input take.wav` and use `read(0)`. FFT and band filters take 16 to 1,048,576 frames at a time. For larger inputs use `windows` and `read` as in `mud search --docs "Long recordings"`.

## Measurement plans

**Use only MUD for audio generation, processing, analysis and verification.** No Python or external audio tools. For repeated renders or a custom metric, write a `measure` block. Run `mud lang list --context measure` to see the available functions.

Save this as `Checks.mud`. It measures gain at three frequencies with a 64-frame block size. The processor compiles once. Each `render` starts with fresh state and compensates reported latency.

```mud
measure {
    for i in 0..3 {
        let f = at(list(220, 440, 880), i);
        let dry = sine(f, 1s, 0.25);
        let wet = dry |> render(64);
        let before = dry |> slice(500ms, 1s) |> samples |> rms;
        let after = wet |> slice(500ms, 1s) |> samples |> rms;
        report frequency_hz = f;
        report gain_db = after / before |> db;
    }
}
```

```sh
mud check Checks.mud
mud analyze Checks.mud --plugin Sound.mud --save out/checks.json --plot out/gain.svg
```

The pipe `|>` passes the left side as the first argument. `dry |> render(64)` means `render(dry, 64)`. Arithmetic runs first, so `after / before |> db` converts the ratio. Bind a render once when several measurements need its output.

For recordings, pass `--input take.wav` and use `read(0)` in place of `sine(...)`. For steady pitch and sidebands use `wet |> periodic(f)` with the expected output frequency. For vibrato isolate one component with `instantHz`. For formant and harmonic envelope measurements, `partials` returns peak frequencies and levels for a model you can fit with `fit`. See `mud search --docs "Measurement functions"`.

`report` appends a number or series in evaluation order. Each named metric has count, mean, min, median, p05, p95, max and max_index. Read `--fields metrics.gain_db.median,values.gain_db` or use `--full` for every observation. With a unity control, try `--expect metrics.gain_db.min=-0.01..0.01 --expect metrics.gain_db.max=-0.01..0.01`. A missing, undefined or out-of-range result fails. Choose bounds appropriate to your stimulus.

Use `mud lang list --context measure` or `mud lang describe partials`. See `mud search --docs "Long recordings"` for streaming and `mud search --docs "Model fitting"` for least squares.

## Audition

Start with `mud render audition FILE` (substitute the entry path). This runs a ten-second demo or `--input source.wav` and compensates declared processing latency. Each pass gets a new directory. Listen to `clip.wav` for dry then level-matched wet around the largest residual. Open `spectrum.png` for reference versus effect, stereo phase, coherence and mono loss, `time.png` for a multiresolution stereo spectrogram, `levels.png` for both channels or `change.png` for continuous stereo Δ dB and a time–frequency map of B−A. `report.json` records measurements and settings. Use `--out` with a new or empty directory.

## Analysis windows

Use `mud analyze take.wav --window 0.2..0.38,0.74..0.86 --fields windows.rms,windows.peak`. Supply up to 16 comma-separated intervals in seconds or repeat `--window`. Results follow request order. With one window, select `rms` directly. For several, use `windows.0.rms` for the first or `windows.rms` for every value. Use `--expect windows.0.peak=0..1` to check one result.

Each window resets processor state and local time. Render the continuous signal first to preserve history. When measuring close to a loud tone, filter the whole render with `band` before slicing to reduce leakage from the window edges. Request one window at a time for `--plot`.

For stereo history, use `mud analyze take.wav --fields history.rows.correlation,dynamics.timeline.rms_dbfs`. Use `--at 0.25,0.75 --fields points.rms_dbfs` for specific times. Options such as `--channel`, `--expr`, `--plugin`, `--against`, `--freq` and `--bands` switch WAV analysis to a single channel. Measure the plain WAV separately for stereo dynamics and clipping. `mud analyze compare` always nests interval results under `windows`, even for one interval.

## Loudness

`mud analyze wet.wav --plot levels.png` reads integrated `lufs`, the final complete 400 ms and 3 s windows (`momentary_lufs` and `short_term_lufs`), `lra_lu` and `true_peak_dbtp`. A short or silent clip can return null. `peak_dbfs` measures sample peaks. True peaks use 4× interpolation below 96 kHz, 2× below 192 kHz and sample peaks at 192 kHz. Check `clipped_samples` and the dry/wet level change before judging timbre. Use `--at 0.75,1.25` for points on the timeline.

## Plots

Every standalone measurement accepts `--plot figure.png` or `--plot figure.svg`. Ask `mud analyze NAME --help` about its units and output fields. Start with the summary. Use `--full` only when you need every row or bin. `mud render focus wet.wav --low 3000 --high 7000 --offset 0.4 --seconds 0.5 --out s.wav` isolates a frequency range for listening and reports the retained energy. Its FFT mask has a four-bin transition on each side.

## Render

Replace FILE with the plugin entry path. The CLI accepts physical parameter values without unit suffixes. Time flags use seconds unless named `-ms`. Repeated `--set` and `--at` flags set initial values and exact automation times. WAV output is stereo float32.

```sh
mud render generate demo --seconds 10 --out out/dry.wav
mud render FILE --align --input out/dry.wav --out out/wet.wav
mud analyze compare out/dry.wav out/wet.wav --hz 3000,16000 --plot out/change.png --match out/matched.wav
mud analyze out/matched.wav --at 0.25,1.2 --plot out/levels.png
mud render listen out/matched.wav --offset 1 --seconds 3 --out out/clip.wav
mud render FILE --signal sine --freq 1000 --amp 0.25 --out out/tone.wav
mud analyze harmonics out/tone.wav --freq 1000
```

## Listen

Send the original WAV to your audio tool. For a large file or a specific passage, extract a shorter clip at the original sample rate. Use the same time range for dry and wet. Never downsample for listening.

```sh
mud render listen out/matched.wav --offset 1 --seconds 2 --out out/clip.wav
```

This writes a stereo float32 WAV. Open the clip with your client's audio tool. Keep audio bytes out of text.

`--preview` writes stereo PCM16 at the source rate. Gain stays at unity unless PCM16 would clip. Check `gain_db` before comparing levels. To hear a quiet tail, normalize a separate copy with `--peak 0.84` or `--peak -1` for −1 dBFS. This also selects PCM16. Only an explicit `--rate` changes the sample rate and selects PCM16. Measure the original WAV.

## Frequency plots

```sh
mud analyze spectrum out/tone.wav --hz 3000
mud analyze spectrum out/wet.wav --channel stereo --against out/dry.wav --hz 3000,16000 --plot out/fft.png
mud analyze spectrogram out/wet.wav --at 0.5,1.25 --hz 3000,16000 --plot out/time.png
mud analyze response FILE --hz 1000
mud bench FILE --rate 48000 --block 128 --automate
```

For one spectrum frequency use `--hz 440 --fields hz,dbfs`. For several use `--hz 440,880 --fields points.hz,points.dbfs`. Omit `--hz` for FFT arrays such as `dbfs.12`. With `analyze spectrum --against`, a requested bin's `delta_db` is wet minus dry, null below −120 dBFS on either side. `analyze compare` can report a bounded cut when its output hits the −160 dBFS floor. Spectrogram `edge` requires `--plot`.

## Spectral peaks, persistence and drift

Use `--window 3..22` on `analyze`, `spectrum`, `spectrogram`, `harmonics` or `decay` to read only seconds 3 through 22 of a continuous render. The end is exclusive. Times such as `--at` start at zero inside the selection. A spectrum reference uses the same interval.

```sh
mud analyze spectrum out/tail.wav --window 3..22 --fft 1048576 --fields peak_hz,summary.peaks,summary.secondary_dbc
mud analyze spectrum out/tail.wav --window 3..22 --fft 65536 --fields tracks
```

The first command separates close tones. Spectrum accepts powers of two through 4194304. Padding a short recording gives a finer grid without adding information. `secondary_dbc` is the second distinct peak relative to the strongest. A single detected lobe has no measurable secondary.

The second command follows local peaks over multiple half-overlapping Hann windows. Each track counts windows with a peak of at least −100 dBFS within one bin of the aggregate peak’s center bin. `persistence` is the fraction of windows with a match. `drift_hz` is maximum minus minimum matched frequency and needs at least two matches. A large glide can leave that neighborhood. Inspect the spectrogram for moving tones.

## Stereo spectrum

`spectrum` and `spectrogram` accept `--channel stereo` to average power across both channels. The default is left. For phase issues, use `mud analyze spectrum file.wav --channel stereo --hz 80,440,5000`. `rl_phase_deg` is R−L, `coherence` is magnitude squared. Low coherence makes phase hard to interpret. Coherence requires two non-overlapping windows with energy in both channels at that bin. `mono_loss_db` measures loss when listening to (L+R)/2. `mono_null` flags cancellation. Query `--fields stereo.worst_fold` for the worst bin above the signal gate.

## Spectrogram

Open the PNG to inspect a single recording or a pair. `--against` gives both panels the same time, frequency and level scales. A is the first WAV and B is the second. Use a common `--window` if the durations differ.

```sh
mud analyze spectrogram take.wav --channel stereo --plot out/time.png
mud analyze spectrogram dry.wav --against wet.wav --channel stereo --diff --plot out/pair.png
mud analyze spectrogram dry.wav --against wet.wav --channel stereo --diff --window 0.2..0.9 --band 200..3000 --db=-90..-10 --plot out/detail.png
```

**Difference.** `--diff` adds a map of spectral magnitude changes. Orange means more in B, blue means less. Brightness encodes the absolute magnitude difference in dBFS. Opposite polarity alone leaves this map dark. For a phase-sensitive residual use `mud analyze compare dry.wav wet.wav --difference out/residual.wav` on aligned recordings at the same rate.

**Resolution.** The adaptive plot uses longer windows for bass and shorter ones for attacks. It accepts different sample rates and compares up to half the lower rate. Numeric results use a Hann grid (1024 samples by default). Specifying `--fft` or `--hop` draws that grid and requires matching sample rates. Hatching marks gaps. Check a suspected smear at another window size and away from selection edges.

**Coordinates.** Plot times are absolute. Numeric times and `--at` start at the selected window. Measurements, including `edge`, refer to A. `--band` and `--db` change only the display. The default color range spans 100 dB with a ceiling rounded up to the next 10 dB from the loudest visible cell. Set the same limits on separate plots.

**Interactive review.** For a viewer someone can explore, use `--plot out/pair.html`. Drag to zoom, Shift-drag to pan, or adjust the color scale. Browser zoom uses saved pixels. Rerun with the displayed flags to resolve more detail from the WAVs.

Use `--at 1 --hz 440 --fields points.0.time_s,points.0.hz,points.0.dbfs` for the nearest cell. Points are ordered by time then frequency. Automatic hops include partial edge windows. Explicit hops use complete windows from sample zero. Check `covered` and `unmeasured` for gaps.

`--page 80,10,3,8 --fields dbfs,selection` reads three windows by eight bins from row 80, bin 10 (zero-based). Center time is `first_center_s + row × hop_seconds`. A plot or `summary` scans the file.

## Edges

The Edges strip highlights possible clicks between FFT windows by checking the original samples. Each pixel keeps the highest local crest factor of the fourth difference (scaled by 1/16, ±72 samples, −100 dBFS noise floor). Orange marks 15 dB or more. Natural attacks can trigger it too. With `--plot`, use `--fields edge` for the strongest edge’s zero-based frame, time, channel and contrast. A null means no edge rose above local RMS.

## Long recordings

For the whole file use `mud analyze take.wav --channel left` for continuous peak, difference, sum and RMS statistics or `mud analyze spectrum take.wav --channel stereo` for a power spectrum. Add `--window 3420..3421` to isolate a second near the end. `mud analyze take.wav --plugin Detector.mud` processes sequentially, preserving state across reads. Without a channel, files over 24 million frames use the streaming sample report. The full stereo loudness timeline and spectrogram image require a selection of up to 24 million frames.

For custom analysis in bounded memory save this as `Scan.mud`. Run `mud analyze Scan.mud --input take.wav --plot out/peaks.png`. Repeat `--input` to scan more recordings. The code reads complete one-second windows in order, including audio past the in-memory limit. Each index is relative to its own file.

```mud
measure {
    for file in 0..inputCount {
        for i in 0..windows(file, 1s) {
            let bins = read(file, i*1s, (i+1)*1s) |> spectrum;
            report recording = file;
            report second = i;
            report peak = bins.magnitude |> max;
            report peak_hz = bins.hz |> at(argmax(bins.magnitude));
        }
    }
}
```

Inspect the level before interpreting a frequency on silence. For overlap choose a hop, e.g. `windows(file, 1s, 250ms)` with `read(file, i*250ms, i*250ms+1s)`. Lengths and hops must each span at least one sample. MUD rounds each absolute boundary to the nearest frame, with ties going forward. At 44.1 kHz, adjacent 1 ms windows contain 44 or 45 frames and cover the entire second. Calling `render` per window resets state. To study tails or attacks, render with prior audio intact and then slice the result.

## Measurement functions

`measure` runs offline. It can access only the inputs and processor supplied on the command line. Audio I/O and analysis calls are unavailable in `process` and `spectral`. Write `let` bindings, half-open `for i in 0..count` loops and `report` statements. Counts must be positive. Use seconds or milliseconds on time arguments, e.g. `100ms`. Numeric calculations use double precision. Audio channels use Float samples.

- Generate audio with `sine(440Hz, 1s)`, `noise(1s)`, `impulse(1s)`, `sweep(1s)` or `signal(vector, rate)`. Combine partials with `sines(hz, amplitudes, phases, duration, rate)`. Use `read(0)` for the first WAV or `read(0, start, end)` for a region. `render(x, 64, key)` supplies a sidechain. Repeat `--set id=value` for fixed settings.
- Access `samples(x)`, `left(x)`, `right(x)`, `frames(x)`, `rate(x)`. Single-channel measurements default to left. Use `--channel right` to change it. `slice(x, 0s, 1s)` selects audio. `slice(v, 0, 2048, 4)` selects every fourth series element, excluding the end.
- Use `list`, `range`, `at`, `mask`, `diff`, `cumsum`, `rollingMax`, `corr`, `quantile`, `mean`, `median`, `sd` and `rms` on numeric series. Arithmetic and comparisons pair equal-length series or broadcast a scalar. Comparisons return 0 or 1. Both arms of `select` run. Guard divisions and logarithms before evaluating them.
- `stats(audio)` includes `peak_frame`, `rms`, `step` and `third`. `periodic(audio, hz)` includes `off_harmonic_db`, `level_range_db` and `residual_db`. Use `decay(audio)` for reflection timing or `room(audio)` for broadband RT60 estimates.
- `spectrum(audio, size)` returns one-sided Hz, real, imaginary, phase and magnitude series as `hz`, `real`, `imag`, `phase` and `magnitude`. The Blackman-Harris window scales a bin-centered tone to peak amplitude. Phase uses radians. Omit size for the input length or zero-pad to a larger size. `partials(audio, hz, count, width)` interpolates spectral peaks around harmonic multiples. Frequency and width are in Hz. Check peak levels before interpreting pitch.
- Use `band(audio, lo, hi, transition)` for a zero-phase passband. Filter before slicing to limit leakage from nearby tones. See `mud search --docs band`. `instantHz(audio, lo, hi, transition)` gives one analytic phase difference per adjacent sample pair. Isolate one component, exclude filter edges and gate quiet intervals before interpreting vibrato or pitch. This estimator assumes a single component.
- Each buffered clip holds up to 24 million frames. FFT and band operations accept 16 to 1,048,576 frames, subject to cycle and guard constraints. Series and total observations are limited to 4,194,304 elements. Plot up to 16 reports together. Split large batches at file boundaries.

## Model fitting

Fit bounded parameters against a residual vector. The fourth argument uses the current `coeff` series. Use numeric operations there and keep the residual length fixed. Check RMS error and parameter sensitivity before interpreting a fit. Save as `Fit.mud` and run `mud analyze Fit.mud --expect metrics.slope.mean=1.99..2.01`.

```mud
measure {
    let x = range(12);
    let y = 2*x + 3;
    let model = fit(list(1, 1), list(0, 0), list(5, 5),
                    at(coeff, 0)*x + at(coeff, 1) - y);
    report slope = at(model.params, 0);
    report error = model.rms;
}
```

## Custom measurements

Use `mud analyze FILE.wav --channel left` for a single channel, a formula or a stateful detector. The same MUD compiler runs the plugin and the detector. The original processor and WAV stay untouched.

```sh
mud analyze out/wet.wav --against out/dry.wav --expr 'input - sidechain |> abs' --fields mean,peak,peak_frame
mud analyze out/wet.wav --expr 'select(abs(input) > 0.25, 1, 0)' --fields mean
mud analyze out/wet.wav --expr '(input - other) * 0.5' --fields rms_dbfs
```

The first measures absolute error, the second the fraction of samples over a threshold and the third the stereo side level. Use `--channel right` to read the right result. `input` is the current channel and `other` the opposite channel. Align the reference first. `--against` exposes it as `sidechain` and compares the measured stream with the unmodified reference at the same sample rate and selected length.

For a running count or a filter, save a processor such as `Crossings.mud`. Write the quantity to `output` and select `last` for the final state.

```mud
plugin Crossings "CtUp" {
    param threshold: Float = 0 in -1..1;
    state prev = 0;
    state count = 0;
    process {
        let above = input > threshold;
        count = count + select(above && prev <= threshold, 1, 0);
        prev = input;
        output = count;
    }
}
```

```sh
mud render generate sine --freq 220 --seconds 1 --out tone.wav
mud analyze tone.wav --plugin Crossings.mud --set threshold=0.2 --fields last --expect last=220..220
```

Use `mud search analyze fields` to choose a reduction. Each `--expect FIELD=MIN..MAX` checks inclusive bounds before projecting fields. Missing, undefined and out-of-range values fail. For an array use an index such as `bands.0.shift_hz`. Keep thresholds specific to the test signal.

## Clicks and transitions

```sh
mud analyze out/wet.wav --against out/dry.wav --window 0.3..0.4 --fields max_step,max_third_difference
```

The largest absolute first and third differences flag sudden changes. The frame is the last sample of the difference, zero-based within the selection. Ratios compare the two maxima in that window, which can occur at different times. A zero reference maximum gives a null ratio. Check both channels and listen at the indicated time. Attacks can also produce large steps.

`--window START..END` selects seconds before running a detector. Its state and timestamps start at the selection. For channel or detector checks, `--plot` places the maximum absolute value in each interval on that timeline. For a check that needs earlier history, render the detector on the full input with `mud render`, then select a window in that WAV.

## Transient preservation

Render the full lead-in, compensate declared latency once and locate each attack in the dry signal. Reuse those times on the wet signal. Moving the window to the wet peak can hide a delayed attack. Measure the level change in the first millisecond, the following few milliseconds and the sustained body separately. Report the window lengths, event count and worst timestamp.

In a `measure` block, use `dry |> slice(t, t + 5ms) |> samples |> rms` and the same chain on `wet`. For a band-limited attack, apply `band` to a longer interval before slicing. Check the unfiltered signal too. A zero-phase filter can spread energy across the onset. Test the same events in bypass and verify that the timing and gain errors disappear.

## Phase continuity and vibrato

For a controlled tone, sweep or vibrato test, isolate one component with `instantHz`. Exclude quiet spans and filter edges. Compare the measured frequency with the intended trajectory. Multiply the difference in Hz by `360 / rate(wet)` to express phase increment error in degrees per sample. A single phase jump can disappear in an average. Inspect the largest deviations and their timestamps alongside unfiltered sample differences.

For vibrato preservation, follow the same harmonic through several complete cycles before and after processing. Convert both tracks to cents relative to their own local centers. Compare depth and modulation rate, and measure onset delay separately. A pitch change can move a harmonic outside a fixed passband. Check that it remains isolated throughout the sweep.

## Harmonic envelope and formants

Measure a sustained input at more than one fundamental. Extract `partials` around each signal's own fundamental. For harmonic envelope accuracy, compare the levels in dB of corresponding resolved partials, recording any overall level adjustment. Report missing peaks separately.

For formant preservation, compare resonances in absolute Hz. With a known test envelope, fit the same model to the dry and wet peaks using `fit`. Record the fitted centers, residuals and sensitivity to the starting point. Sparse harmonics can leave a center poorly constrained. Check the dry fit against the known envelope before attributing a shift to the processor.

## Sidebands and amplitude modulation

For inharmonic noise and sidebands, use `periodic` on a steady note and inspect `off_harmonic_db`. Compare against the same clean input and vary the guard width. Energy close to a harmonic can fall inside the guard. Check individual peaks with `spectrum` before interpreting their source.

For unwanted amplitude modulation, inspect `level_range_db` and the count of silent cycles. Compare with the dry control and check the full envelope for isolated dropouts. Use a stationary carrier first. Vibrato changes the apparent cycle boundaries.

## Periodicity and band shifts

```sh
mud analyze out/wet.wav --freq 220 --window 0.5..1 --fields periodic
mud analyze out/wet.wav --against out/dry.wav --bands 300..900,900..1800 --fields bands
```

Use `--freq` for a known, steady **output** fundamental. Pitch drift, vibrato and an incorrect frequency all raise the residual. Compare with a clean control. Use at least nine periods and 128 samples. For fractional periods, interpolation reserves 24 samples at each end. Only complete cycles contribute to the following two measurements.

- `periodic.residual_fraction` is the fraction of AC energy left after subtracting the average cycle at matching phases. `residual_db` expresses that power ratio in dB.
- `periodic.level_range_db` is the 95th minus 5th percentile of cycle RMS levels in dB after removing each cycle's DC. Check `silent_cycles` for dropouts.

The spectrum uses the entire selection, a four-term Blackman-Harris window and up to 1,048,576 frames. `periodic.off_harmonic_fraction` counts the share of power outside ±`--guard-hz` around DC and every harmonic. The default guard is four FFT bins. A wider guard can hide close sidebands.

`--bands` accepts up to 32 inclusive Hz intervals. Each reports percent of total power and a power-weighted centroid. `shift_hz` is measured minus reference centroid. With `--freq`, `harmonic_centroid_hz` uses the average cycle's harmonics alone. Centroids below the relative power floor (−120 dB), undefined ratios and logarithms of zero return null.

## Custom signals

For a repeatable stimulus beyond `mud render generate`, save a source processor such as `Partials.mud` and render it on silence. This example adds 5 Hz amplitude modulation to three harmonics.

```mud
plugin Partials "PtlZ" {
    param root: Hz = 220Hz in 50Hz..1000Hz;
    process {
        let p = tau * phasor(root);
        let envelope = 1 + 0.1 * sin(tau * phasor(5Hz));
        output = envelope * (0.3*sin(p) + 0.15*sin(2*p) + 0.1*sin(5*p));
    }
}
```

```sh
mud render Partials.mud --signal silence --seconds 1 --out partials.wav
mud analyze partials.wav --freq 220 --bands 150..520,900..1300 --expect periodic.level_range_db=1.6..1.8
```

## Signals

Sources include impulse, sine, two-tone, sweep, pink, square, silence and an original stereo demo. Use `noise` for identical L/R samples or `stereo-noise` for independent channels. Set `--tail` to append silence, or `--tap NAME` to monitor a declared observation. Analysis reports integrated loudness, true peak, correlation and clipping. Match scales B to the loudness of A and can exceed full scale. Listen at a comfortable level. Compare assumes aligned signals. Find cuts in `detail.loss`, added energy in `detail.gain` and the strongest B−A event in `detail.peak`. `points.0.hz` reports the measured bin. `--save` keeps every bin. Response is a finite dual-mono impulse measurement. A nonlinear or modulated effect has no single fixed transfer function. Harmonics requires a steady tone. Benchmark times cover the native stereo kernel.

## Echo tails

For a delay try `mud render FILE --input dry.wav --align --tail 12 --trim-tail -90 --out echoes.wav`. Trimming applies only to added silence. Both `render` and `audition` search all 12 seconds for the last sample above −90 dBFS on either side and retain up to 250 ms after it. Inspect `--fields tail`. If `guard_clipped` is true, increase `--tail`. Choose a cap longer than the gap to the latest echo you expect.

## Tests

For regression tests, put `Name.test.json` beside `Name.mud`. Choose `signal` or `input` (a WAV inside the suite directory). Use `sidechain` and `sample` for independent WAV paths in that directory. With multiple keys, use an array in bus order, e.g. `"sidechain":["kick.wav","snare.wav"]`. Bounds are inclusive. Adapt them to your effect.

```json
[{"name":"finite demo","signal":"demo","seconds":3,"expect":{"faults":[0,0],"clipped_samples":[0,0]}}]
```

Use dotted keys like dynamics.balance_db or band_power_fractions.3. Check latency_samples for declared delay. Use "align": true to compensate FFT or oversampling delay. Set `bpm` to simulate host tempo. Other keys are `rate`, `block`, `amp`, `freq`, `tap`, `set` (e.g. `["level=-3"]`), `at` (e.g. `["1:level=-6"]`) and `windows`. See [Assertions](audio.md#assertions) for time slices and [Band assertions](audio.md#band-assertions) for gain by frequency. `mud test FILE` runs all checks. `mud test FILE --case "finite demo" --out demo.wav` runs one named case and saves its passing output.

## Assertions

Check sections of the same render with up to 16 windows. Use half-open seconds [start,end) with each endpoint rounded to the nearest frame. Analysis starts fresh per slice. DSP retains all earlier state. Expect at least one metric per window. Keep faults and latency_samples in whole-case expect.

```json
[{"name":"narrow","signal":"stereo-noise","seconds":3,"at":["1.77:width=0"],"windows":[{"start":1.9,"end":2.6,"expect":{"side_peak":[0,1e-7],"mid_rms":[0.001,1]}}]}]
```

side_peak checks the largest absolute (L−R)/2 across every frame. mid_rms checks that the center stays audible. Read `--fields cases.0.windows` for exact frame boundaries and measured values. `peak_frame` is relative to its slice.

## Band assertions

Use `bands` on a test or inside a window. Each check measures the stereo RMS gain from dry input to output or tap, like `analyze compare --bands`. Set `align` for delayed processors. An optional `channel` selects left, right, mid or side. Both levels must reach −120 dBFS. Up to 16 distinct ranges per test share one filter bank. Case `fft` defaults to 4096.

```json
[{"name":"keep air","input":"audio/ref.wav","align":true,"bands":[{"hz":[11000,19000],"gain_db":[-0.05,0.05]}]}]
```

Use a relative WAV path beside or below the suite. The recording supplies its rate and duration. Optional `seconds` selects a prefix. To generate a stimulus instead use `"signal":"stereo-noise"`. Read `--fields cases.0.bands.gain_db` or `--fields cases.0.windows.0.bands`.

For power outside a band in the output alone, use [Out-of-band power](audio.md#out-of-band-power).

## Out-of-band power

`outside_db` measures the fraction of output energy outside the given inclusive Hz range. Use this to catch pitch swoops and modulation sidebands. In a test or window pick one of `gain_db` or `outside_db` per band entry.

```json
[{"name":"pitch","signal":"sine","freq":440,"seconds":1,"windows":[{"start":0.5,"end":0.74,"bands":[{"hz":[380,500],"outside_db":[-300,-28]}]}]}]
```

Add your `at` events and check intervals around them. Each interval uses one Hann FFT at its exact length (16–262144 frames). Allow at least two bin widths for the band. Silence fails. The floor is −300 dB. The stereo default adds left and right power. For one component use `"channel":"side"`, `"mid"`, `"left"` or `"right"`.

## Stress replay

A HEADROOM warning means the highest-peak stress case exceeded 0 dBFS. `stress.over_samples` counts left and right samples above full scale in that case. Float audio can carry the overshoot. Downstream outputs may clip. Replay the case, compare with the default controls and check the intended gain range even when `faults` is zero.

Automatic stress tests and `mud bench` play a repeated chord with retriggers, sustain and expression when MIDI is enabled. Sidechains receive a separate key signal. Inspect `silent`, `midi_events_per_cycle` and `sidechain_active`. A silent pass only checks numerical behavior. Confirm sound with a named test. Bench reports `output_peak` and `over_full_scale_frames` across measured blocks.

On macOS, `mud bench` schedules each callback at the audio rate. `deadline_misses` includes late wakeups. Check `kernel_deadline_misses` for elapsed processing time alone. Use `--unpaced` for consecutive callbacks, the default on other platforms. The JSON field `realtime` records the mode.

`mud test FILE --out worst.wav` writes the float stereo output of the highest-peak automation run. Inspect `--fields stress` for the peak frame and channel, noise seed and amplitude, initial settings, targets and exact change frame. The raw WAV includes latency. `mud analyze worst.wav --at SECONDS` measures a neighborhood.

Use the reported case, e.g. `mud test FILE --replay 48000/31 --out again.wav`. Use `48000/31/stereo` for independent channels. A replay runs only that case. Effects reading the other channel test both layouts automatically. Keep the parameter order, ranges and latency unchanged to repeat the same stimulus across DSP edits. The stress peak is a sample peak across a finite set of cases. It gives no upper bound on true peak. Check real signals too.

## Fields

Search without audio first. `mud search analyze compare gain` finds paths and example flags. `mud search analyze fields` lists top-level keys. `[]` means an array. Fields can depend on options or be null.

`--json` preserves measured values at full precision. `--full` expands arrays. An explicit `--budget N` still limits stdout. `--fields metrics.lufs,metrics.true_peak_dbtp` selects render metrics. For `analyze` the same fields are top level. Use `--save out/file.json` to store the complete result.

For a column use `--fields points.hz,points.dbfs`. Results follow row order, including null readings. An explicit number selects one row, e.g. `points.0.dbfs`. Nested columns work too, e.g. `points.reference.dbfs`. Get all parameter IDs and defaults with `mud inspect FILE --json --fields params.id,params.default`. Selected columns include every row. An absent key on any row raises an error.

## Experiments

```sh
mud analyze probe FILE --hz 440,3200,12000,16000 --db -24,-12 --plot out/gain.png
mud analyze probe FILE --hz 440,3200,12000 --together --db -18 --rate 44100,48000,96000,192000
mud analyze probe FILE --hz 5100 --db -3 --window 0.003..0.015,0.5..0.58
mud analyze compare a.wav b.wav --window 0.103..0.115,0.6..0.68 --plot out/burst.png
mud analyze sweep FILE --vary mix=0,0.5,1 --input out/dry.wav --plot out/grid.png --save out/grid.json
mud render FILE --signal impulse --seconds 6 --out out/ir.wav
mud analyze decay out/ir.wav --plot out/decay.png
mud analyze decay out/ir.wav --period-ms 410 --start-ms 400 --plot out/repeats.png
```

## Probe

- `probe` settles for 0.25 s and measures 0.25 s after compensating declared latency. Use `--warmup` and `--seconds` to change this. A regression at each exact frequency gives left and right gain and phase. `--db` is peak dBFS per sine. Separate passes also return left-channel THD and THD+N in dB relative to the fundamental. `--together` fits simultaneous sines jointly. Their sum can exceed full scale. Use the same tone set at several levels for dynamic processors. `--fields rows.1.left.gain_db,rows.1.right.gain_db` selects the second measurement.

## Attack windows

- Use `--window START..END,START..END` in seconds to compare an attack and a held note. Each interval includes its first sample and excludes its last. `probe` drives continuously from t=0 through all intervals. Use windows in place of `--warmup` and `--seconds`. Explicit frequencies need at least three cycles per interval. For several rates `--rate 44100,48000,192000` runs the same tone set below their shared Nyquist. Rows follow rate, level, setting, interval, then frequency.

## Band

Filter before slicing for a band measurement near a loud tone. Cutting out a short interval first can spread the tone into neighboring bins. Keep audio on both sides of the interval, apply the same filter to both renders and measure away from the filter edges. Check the transition width against the nearest tone.

```mud
measure {
    let dry = read(0);
    let wet = read(1);
    let a = dry |> band(800Hz, 1200Hz, 50Hz) |> slice(200ms, 400ms) |> samples |> rms;
    let b = wet |> band(800Hz, 1200Hz, 50Hz) |> slice(200ms, 400ms) |> samples |> rms;
    report dry_rms = a;
    report wet_rms = b;
}
```

Save as `Checks.mud` and run `mud analyze Checks.mud --input dry.wav --input wet.wav --fields values` on aligned clips at least half a second long. This measures the left channel by default. For long recordings use a padded region of up to 1,048,576 frames per input. For stereo gain over many intervals use `mud search --docs Bands`.

## Bands

`mud analyze compare dry.wav wet.wav --bands 3000..5000,11000..18500` measures stereo RMS change in two passbands, in Hz. Align the renders first. Each range uses the `focus` filter, with four-bin cosine shoulders outside the edges and `--fft 4096` by default. Overlapping filters share energy. Use `--fields bands.gain_db` for all changes, `bands.0.a.rms_dbfs` for the first dry level. B−A measures the raw residual. Band gain is null if either component is below −120 dBFS RMS. Correlation uses the same gate for stereo RMS. Add `--window 0.1..0.13,0.3..0.5` to measure the filtered audio in sample-aligned regions. Rows follow band order, then window order. `--plot change.png` includes measured levels and the residual map.

## Compare

- `compare` with `--window` measures actual RMS gain (B/A) on aligned recordings, plus L, R, mid, side, peak, difference and correlation. Select `--fields windows.0.gain_db,windows.1.gain_db` or `windows.0.a.peak_dbfs`. A silent numerator or denominator makes gain null. Local queries skip file-wide analysis unless you ask for it with `--hz`, `--plot`, `--match`, `--save`, `--full` or other fields.

## Sweep

- `sweep` runs the same input across control settings. Use your own parameter names in `--vary`. Each repeated flag adds a dimension. Both commands support `--set id=value` and `--vary id=a,b,c`. They reset the processor between conditions. `sweep` reports loudness, peak, stereo and clipping extremes. `--save` keeps every row. The default input is the ten-second stereo demo.

## Decay

`mud analyze decay ir.wav` reports peaks, spacing and remaining energy. `crossings.db60.elapsed_ms` measures a crossing from onset. For repeats, `--period-ms` gives `periods.step_db`, `periods.balance_db` (R−L) and `periods.centroid_hz`. `--start-ms` counts from the file start.

`mud analyze decay ir.wav --rt60` takes a clean room impulse response. Arrival is the first sample above −80 dB relative to each channel’s peak. T20 and T30 estimate reverberation time by extrapolating a 60 dB drop from −5 to −25 or −35 dB of reverse-integrated stereo energy, broadband and in reverse-filtered octave bands. Null indicates insufficient span, too few samples, R² below 0.98 or too much energy in the last 50 ms. Use `mud search analyze decay rt60` for fields.

## Tables

For these commands, `--plot` is optional. In JSON summaries `probe` uses a compact `table` for several measurements. Its first column indexes `groups_dbfs_settings`. For rate and time grids it indexes `groups_dbfs_settings_rate_start_s_end_s`. `decay_ms` abbreviates the full `crossings` object. `--fields`, `--save` and `--json --full` use the full result.

## Presets

For native plugins see [Preset bank](views.md#preset-bank).

```sh
mud analyze sweep FILE --presets bank.json --input keys.wav --input drums.wav --clips out/pairs --save out/matrix.json
```

Use `[{"name":"Dry","set":{"mix":0}},{"name":"Wet","set":{"mix":1}}]` in `bank.json`. Each `set` maps IDs to numbers or choice names like `"quality":"Eco"`. Missing controls stay at defaults. A fixed `--set` can supply an ID absent from the whole bank. Choose named presets or a `--vary` grid. You can mix WAVs with generated audio in the same batch, e.g. `--input keys.wav --signal demo --signal pink --signal two-tone`. WAVs run first in their input order at the file rates, then generated signals run in their signal order. In a mixed batch `--amp`, `--freq`, `--seed` and `--rate` apply to generated audio. `--seconds` and `--tail` apply to every source.

## Mono compatibility

`mud analyze sweep FILE --presets bank.json --input dry.wav --fields worst_mono` finds the preset and interval with the largest mono loss. `worst_mono.row` indexes the zero-based rows. `start_s` and `end_s` bound the interval. `mono_null` means complete cancellation. `mono_loss_db` is the loss for the entire clip.

Use `--fields rows.settings,rows.worst_mono` for individual presets. Sweep plots show whole-clip values as circles and worst intervals as diamonds. The same measurement is available in `mud analyze wet.wav --fields dynamics.worst_mono`. The grid uses consecutive 100 ms intervals including a shorter final one and ignores RMS below −60 dBFS. No qualifying loss gives null.

## Clips

Each row starts with a reset. Rows follow input order, then bank order. `--clips` needs a new directory. `001-002.wav` plays input 1 dry then matched through preset 2, centered near the dry peak. Query `--fields ranges.lufs_delta,clipped_settings,faults` to find gain changes and faults. `lufs_delta` is wet minus dry, `match_gain_db` is the adjustment applied to wet during audition. A short clip uses RMS if integrated loudness is unavailable. `--save` includes every row in `rows`.

## Run a controlled comparison

Use `mud try Sound.mud --expr 'tanh(input)' --compare --bench` before committing to a change. The optional second argument names a local binding, defaulting to output. The trial checks an in-memory edit, compares aligned audio on the same demo or `--input` WAV and times both kernels for 512 callbacks. Add `--automate` for parameter changes. This is a short unpaced comparison. Confirm the selected version with `mud bench Sound.mud --matrix --automate` and save evidence with `--save out/timing.json`.

These commands use the generated effect's `amount` parameter. Use actual IDs and values in physical units. For user audio substitute the original WAV for `out/dry.wav`. WAVs retain their sample rate. Use fresh output directories for audition and captures.

```sh
mkdir -p out
mud render generate demo --seconds 4 --out out/dry.wav
mud render Sound.mud --input out/dry.wav --align --set amount=0.5 --out out/wet.wav
mud analyze compare out/dry.wav out/wet.wav --window 0.2..0.6,1..2 --fields windows.gain_db
mud analyze out/wet.wav --fields lufs,true_peak_dbtp,clipped_samples,correlation
mud render audition Sound.mud --input out/dry.wav --set amount=0.5 --out out/listen
```

For the untouched gain starter, both windows should measure about −6.02 dB. Its matched A/B should sound almost identical. That is a useful control for the listening method. Change the prediction once you change the DSP.

Open `clip.wav` from the audition folder with your audio tool. Compare attack, body, release and quiet gaps. Read the spectrum, time, levels and change plots for the same material. The automatic clip favors the largest residual. Listen separately at a reported fault, even when the selected clip sounds clean. If audio playback is unavailable, state what you actually measured.

For before/after comparisons use identical notes, tempo, seed, rate, block and input history. Use `--align` once on the processed render to compensate declared latency. Keep raw audio for latency checks. A null test needs sample alignment, matching gain and deterministic state. A large residual can be an intended delay or phase change.

## Choose the smallest experiment that can fail

| Question | Stimulus and measurement | Look for |
|---|---|---|
| Does the control work? | `mud analyze sweep` on one parameter on fixed audio, then automate it in one continuous `render` | Direction, usable range, dead zones and discontinuities |
| Does the tone change with level? | `mud analyze probe` with the same frequencies at several input levels | Gain, harmonics and channel differences at each level |
| Is it stable in mono? | Identical channels, independent stereo noise and an asymmetric source | Mid cancellation, side leakage and frequency-local nulls |
| When does sound arrive? | Short impulse, then silence | Direct path, L/R arrival, reflections, remaining energy and truncation |
| Did a transient break? | Render with preceding audio intact, then `mud analyze wet.wav --against dry.wav --window 0.2..0.3` | Step and third difference peaks, their timing and ratios to dry |
| Does a held tone wobble? | `mud analyze wet.wav --freq 220` on a steady 220 Hz output | Cycle level range, residual and off-harmonic power |
| Does it behave under load? | `test`, then `bench` with automation at a small buffer | Faults, bursts, worst callback and missed deadlines |

## Tone, dynamics and nonlinear processing

```sh
mud analyze probe Sound.mud --hz 100,1000,8000 --db -30,-12,-3 --fields rows.left.gain_db,rows.thd_db
mud analyze probe Sound.mud --hz 1000 --db -12 --window 0.003..0.015,0.5..0.58
mud analyze sweep Sound.mud --input out/dry.wav --vary amount=0,0.5,1 --save out/grid.json
mud render Sound.mud --signal sine --freq 1000 --amp 0.5 --seconds 2 --out out/tone.wav
mud analyze harmonics out/tone.wav --freq 1000
```

Compare early and settled gain. Use intervals long enough for at least three cycles of the lowest probe tone. Separate tones reveal THD and THD+N. `--together` tests interaction between tones. Leave headroom for their sum. For time-varying or nonlinear processing, test multiple levels and listen on real material before drawing conclusions from one curve.

For a linear filter, use `mud analyze response Sound.mud --hz 80,1000,8000 --plot out/response.png`. Check cutoff, resonance, phase and group delay. For a dynamic filter, isolate a changed band and an untouched band. Verify both after the same stimulus.

## Stereo and frequency

```sh
mud analyze spectrum out/wet.wav --against out/dry.wav --channel stereo --hz 120,1000,8000 --plot out/stereo.png
mud analyze compare out/dry.wav out/wet.wav --bands 80..250,3000..5000 --fields bands.gain_db
mud analyze out/wet.wav --at 0.5,1.5 --fields points.correlation,dynamics.mono_loss_db
```

For a sustained sound, render past the end of the input. Measure just the tail with `mud analyze spectrum out/wet.wav --window 2..5 --fft 32768 --fields peak_hz,tracks.0.persistence,tracks.0.drift_hz,summary.secondary_dbc`. Inspect the peak list before deciding which partials are unwanted. A vocal harmonic can look like a resonance. Check the clean musical input and a copy with an added peak. Match peak reduction before comparing damage to the clean input. Check a nearby untouched tone separately. For a short attack use `mud analyze spectrogram out/wet.wav --window 0..0.1 --plot out/attack.png`.

Use `--channel stereo` for coherence, phase and mono loss. Check the measured bin frequency. Low coherence makes phase hard to interpret. A full-file correlation score can hide a short cancellation. Narrow the time window, then inspect the mid and side levels. Confirm a left/right swap mirrors the result when the design is symmetric.

## Arrivals, echoes and room decay

```sh
mud render Sound.mud --signal impulse --rate 48000 --seconds 8 --out out/ir.wav
mud analyze decay out/ir.wav --rt60 --fields rt60.left.ms,rt60.right.ms,rt60.broadband.t30_seconds,rt60.broadband.t30_r_squared
mud analyze decay out/ir.wav --rt60 --fields rt60.bands.hz,rt60.bands.t20_seconds
```

Use a clean impulse response. Separate the dry path when measuring wet arrivals. Move the source while keeping the listener fixed. Predict which channel should lead, measure the delay and level differences, then mirror the position. Check whether early arrivals move independently of the late tail. A decay fit alone cannot verify placement.

T20 and T30 extrapolate a 60 dB drop from shorter measured slopes. Read the fit quality. An isolated impulse has no usable decay slope. For a missing fit, check the noise floor and extend the recording if the tail reaches the end. For discrete repeats use `mud analyze decay out/ir.wav --period-ms 250 --start-ms 240` with the actual repeat spacing. For program material use `--tail` on the render and inspect `tail.guard_clipped` when trimming.

## Crackles, pitch jumps and automation

```sh
mud render Sound.mud --input out/dry.wav --align --at 1:amount=0.2 --at 1.4:amount=1 --out out/move.wav
mud analyze spectrogram out/move.wav --plot out/move.png --fields edge
mud analyze compare out/dry.wav out/move.wav --window 0.99..1.01,1.39..1.41
mud render listen out/move.wav --offset 0.75 --seconds 1 --out out/transition.wav
```

Render through the event from before the note or phrase. Starting the processor at the fault can erase the state that caused it. Inspect the Edges strip even when the spectrum looks clean. Compare the same sample neighborhood in dry and wet. Natural attacks also produce edges. The strongest detected edge can be elsewhere in the recording.

When the problem is easy to hear and hard to see, use `mud render focus out/move.wav --low 3000 --high 7000 --offset 0.8 --seconds 0.6 --out out/transient.wav` to audition one suspect band. Use the same filter on dry. Check the original broadband recording again after the fix.

For tracking problems, capture detector frequency, confidence and correction as separate taps. Test a held note, a glide across a decision boundary, an unvoiced gap and the next onset. Check for a stale pitch during the gap and a jump on reacquisition. Compare the exact requested settings, including extreme values. Replay after changing block size to distinguish a callback boundary from a signal event.

## Play instruments and exercise external inputs

Run this in the instrument starter folder. Use `midiKey(voice)` and `midiVelocity(voice)` for voice state and `c.midiNote(key)` in the editor for held notes. Hold one note while another starts, adjust a control, release both and leave time for the envelope.

```sh
mkdir -p out
mud render Sound.mud --signal silence --seconds 3 --at 0.1:@note60=110 --at 0.4:@note67=90 --at 0.6:amount=0.3 --at 0.9:@note60=0 --at 1.2:@note67=0 --out out/chord.wav
mud analyze out/chord.wav --at 0.05,0.3,0.5,1.1,2.5
```

Verify silence before the first note, pitch, velocity response, overlap and release. Try repeated notes, sustain on and off, and one more note than the voice count. Listen for a stolen voice clicking or a stuck note. The highest literal voice index determines allocation. Velocity falls to zero on release while the key remains available to the tail.

Use `--sample keys.wav` for the file read by `sampleAt`, `--input track.wav` for the audio bus and `--sidechain key.wav` for a separate detector input at the main rate. Test absent, silent and active sidechains. For sample playback check both ends of a short file, a different source rate, replacement and session recall. A user-loaded sample is referenced by path. Bundle a default through `mud.toml` when appropriate.

## Make failures repeatable

Investigate HEADROOM warnings even with zero faults. Replay the reported settings, compare with the defaults and explain any intentional overshoot before delivery.

```sh
mud check Sound.mud
mud test Sound.mud --out out/stress.wav
mud bench Sound.mud --rate 48000 --block 64 --fields mean_budget_pct,p999_budget_pct,max_budget_pct,deadline_misses
mud bench Sound.mud --rate 48000 --block 64 --automate --fields p999_budget_pct,max_budget_pct,deadline_misses
```

Read the stress case, channel and change frame. Reproduce a suspect case with its reported ID, for example `mud test Sound.mud --replay 48000/31 --out out/replay.wav`. The stress render includes latency. Recheck at the user's rate and block size. For spectral processors, repeat the same two-tone test at 48, 96 and 192 kHz. Compare target gain, neighboring gain and callback time independently. Use explicit `--set` values for heavy modes. `--automate` alternates settings each block and can miss steady loads. Aim for zero `deadline_misses` with room for the rest of the session. On a miss repeat the same run, isolate one cost, then recheck the audio and timings. Flag any remaining misses. A silent benchmark needs a separate stimulus check. The benchmark measures the kernel. Host and GPU performance need separate checks.

Keep a test beside the entry file in `Sound.test.json`. This example checks the starter's gain after automation settles. Adapt its signal, event, expected range and time window to the actual design. Append to existing cases.

```json
[{
  "name": "half-level",
  "signal": "sine",
  "freq": 1000,
  "seconds": 1,
  "at": ["0.25:amount=0.5"],
  "expect": {"faults": [0, 0]},
  "windows": [{
    "start": 0.4, "end": 0.9,
    "bands": [{"hz": [900, 1100], "gain_db": [-6.04, -6.00]}]
  }]
}]
```

Use `mud test Sound.mud --case half-level` to isolate it. Confirm the assertion fails when the behavior is deliberately absent in a scratch copy. Set tolerances from the design and measured variation across rates.

## When the evidence disagrees

| Symptom | Next check |
|---|---|
| The meter moves but the sound stays dry | Verify the ID with `inspect`, compare two extreme renders and tap the wet path before the mix. Check host bypass and preset state. |
| The instrument renders silence | Check for `"midi": true` in `mud inspect Sound.mud --json`, send a nonzero note velocity, inspect the voice envelope and confirm a sample is loaded if required. |
| A stereo effect vanishes in mono | Render identical channels, then independent channels. Inspect side energy and phase where both channels have measurable power. |
| A test passes but playback clicks | Repeat with the same host rate, block length, automation and preceding signal. Check a continuous transition and callback deadlines independently. |
| A preview works but a native layer is blank | Rebuild, verify the loaded bundle, inspect one native frame with known input and check the shader's live signal and uniforms. |
| A render sounds better only when louder | Compare the matched pair first. Check raw true peak separately. Never use the matched file to infer headroom. |
