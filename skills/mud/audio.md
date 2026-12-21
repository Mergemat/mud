# MUD audio

## Audition

Start with `mud audition FILE` (substitute the entry path). This runs a ten-second demo or `--input source.wav` and compensates declared processing latency. Each pass gets a new directory. Listen to `clip.wav` for dry then level-matched wet around the largest residual. Open `spectrum.png` for reference versus effect, stereo phase, coherence and mono loss, `time.png` for a multiresolution stereo spectrogram, `levels.png` for both channels or `change.png` for continuous stereo Δ dB and a time–frequency map of B−A. `report.json` records measurements and settings. Use `--out` with a new or empty directory.

## Loudness

`mud analyze wet.wav --plot levels.png` reads integrated `lufs`, the final complete 400 ms and 3 s windows (`momentary_lufs` and `short_term_lufs`), `lra_lu` and `true_peak_dbtp`. A short or silent clip can return null. `peak_dbfs` measures sample peaks. True peaks use 4× interpolation below 96 kHz, 2× below 192 kHz and sample peaks at 192 kHz. Check `clipped_samples` and the dry/wet level change before judging timbre. Use `--at 0.75,1.25` for points on the timeline.

## Plots

Every standalone measurement accepts `--plot figure.png` or `--plot figure.svg`. Ask `mud NAME --help` about its units and output fields. Start with the summary. Use `--full` only when you need every row or bin. `mud focus wet.wav --low 3000 --high 7000 --offset 0.4 --seconds 0.5 --out s.wav` isolates a frequency range for listening and reports the retained energy. Its FFT mask has a four-bin transition on each side.

## Render

Replace FILE with the plugin entry path. The CLI accepts physical parameter values without unit suffixes. Time flags use seconds unless named `-ms`. Repeated `--set` and `--at` flags set initial values and exact automation times. WAV output is stereo float32.

```sh
mud generate demo --seconds 10 --out out/dry.wav
mud render FILE --align --input out/dry.wav --out out/wet.wav
mud compare out/dry.wav out/wet.wav --hz 3000,16000 --plot out/change.png --match out/matched.wav
mud analyze out/matched.wav --at 0.25,1.2 --plot out/levels.png
mud listen out/matched.wav --offset 1 --seconds 3 --out out/clip.wav
mud render FILE --signal sine --freq 1000 --amp 0.25 --out out/tone.wav
mud harmonics out/tone.wav --freq 1000
```

## Listen

```sh
mud listen out/matched.wav --offset 1 --seconds 2 --preview --out out/clip.wav
```

Attach the file with your client's audio tool. Keep audio bytes out of text.

`--preview` writes stereo 48 kHz PCM16. `--rate 24000` halves the size and removes frequencies above 12 kHz. Use 48 kHz for air, and analyze the original render. Preview gain stays at unity unless PCM16 would clip. Check `gain_db` before comparing levels. To hear a quiet tail, explicitly normalize with `--peak 0.84`. Either flag selects PCM16. With no preview flags `listen` preserves source rate and writes stereo float32. No speaker playback.

## Frequency plots

```sh
mud spectrum out/tone.wav --hz 3000
mud spectrum out/wet.wav --channel stereo --against out/dry.wav --hz 3000,16000 --plot out/fft.png
mud spectrogram out/wet.wav --at 0.5,1.25 --hz 3000,16000 --plot out/time.png
mud response FILE --hz 1000
mud bench FILE --rate 48000 --block 128 --automate
```

With `spectrum --against`, a requested bin's `delta_db` is wet minus dry, null below −120 dBFS on either side. `compare` can report a bounded cut when its output hits the −160 dBFS floor.

## Spectral peaks, persistence and drift

Use `--window 3..22` on `analyze`, `spectrum`, `spectrogram`, `harmonics` or `decay` to read only seconds 3 through 22 of a continuous render. The end is exclusive. Times such as `--at` start at zero inside the selection. A spectrum reference uses the same interval.

```sh
mud spectrum out/tail.wav --window 3..22 --fft 1048576 --fields peak_hz,summary.peaks,summary.secondary_dbc
mud spectrum out/tail.wav --window 3..22 --fft 65536 --fields tracks
```

The first command separates close tones. Spectrum accepts powers of two through 4194304. Padding a short recording gives a finer grid without adding information. `secondary_dbc` is the second distinct peak relative to the strongest. A single detected lobe has no measurable secondary.

The second command follows local peaks over multiple half-overlapping Hann windows. Each track counts windows with a peak of at least −100 dBFS within one bin of the aggregate peak’s center bin. `persistence` is the fraction of windows with a match. `drift_hz` is maximum minus minimum matched frequency and needs at least two matches. A large glide can leave that neighborhood. Inspect the spectrogram for moving tones.

## Stereo spectrum

`spectrum` and `spectrogram` accept `--channel stereo` to average power across both channels. The default is left. For phase issues, use `mud spectrum file.wav --channel stereo --hz 80,440,5000`. `rl_phase_deg` is R−L, `coherence` is magnitude squared. Low coherence makes phase hard to interpret. Coherence requires two non-overlapping windows with energy in both channels at that bin. `mono_loss_db` measures loss when listening to (L+R)/2. `mono_null` flags cancellation. Query `--fields stereo.worst_fold` for the worst bin above the signal gate.

## Spectrogram

Spectrogram and B−A plots use frequency reassignment with long windows for bass and short windows for attacks. Color shows dBFS per display row. Numeric output uses a Hann grid (default 1024 samples). Set `--fft` or `--hop` to plot that grid with peak pooling. Hatching marks gaps. See [Edges](audio.md#edges) for clicks.

Use `--at 1 --hz 440 --fields points.0.time_s,points.0.hz,points.0.dbfs` for the nearest cell. Points are ordered by time then frequency. Automatic hops include partial edge windows. Explicit hops use complete windows from sample zero. Check `covered` and `unmeasured` for gaps.

`--page 80,10,3,8 --fields dbfs,selection` reads three windows by eight bins from row 80, bin 10 (zero-based). Center time is `first_center_s + row × hop_seconds`. A plot or `summary` scans the file.

## Edges

The Edges strip highlights possible clicks between FFT windows by checking the original samples. Each pixel keeps the highest local crest factor of the fourth difference (scaled by 1/16, ±72 samples, −100 dBFS noise floor). Orange marks 15 dB or more. Natural attacks can trigger it too. With `--plot`, use `--fields edge` for the strongest edge’s zero-based frame, time, channel and contrast. A null means no edge rose above local RMS.

## Signals

Sources include impulse, sine, two-tone, sweep, pink, square, silence and an original stereo demo. Use `noise` for identical L/R samples or `stereo-noise` for independent channels. Set `--tail` to append silence, or `--tap NAME` to monitor a declared observation. Analysis reports integrated loudness, true peak, correlation and clipping. Match scales B to the loudness of A and can exceed full scale. Listen at a comfortable level. Compare assumes aligned signals. Find cuts in `detail.loss`, added energy in `detail.gain` and the strongest B−A event in `detail.peak`. `points.0.hz` reports the measured bin. `--save` keeps every bin. Response is a finite dual-mono impulse measurement. A nonlinear or modulated effect has no single fixed transfer function. Harmonics requires a steady tone. Benchmark times cover the native stereo kernel.

## Echo tails

For a delay try `mud render FILE --input dry.wav --align --tail 12 --trim-tail -90 --out echoes.wav`. Trimming applies only to added silence. Both `render` and `audition` search all 12 seconds for the last sample above −90 dBFS on either side and retain up to 250 ms after it. Inspect `--fields tail`. If `guard_clipped` is true, increase `--tail`. Choose a cap longer than the gap to the latest echo you expect.

## Tests

Optional `Name.test.json` sits beside `Name.mud`. Choose `signal` or `input` (a WAV inside the suite directory). Use `sidechain` and `sample` for independent WAV paths in that directory. With multiple keys, use an array in bus order, e.g. `"sidechain":["kick.wav","snare.wav"]`. Bounds are inclusive. Adapt them to your effect.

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

Use `bands` on a test or inside a window. Each check measures the stereo RMS gain from dry input to output or tap, like `compare --bands`. Set `align` for delayed processors. An optional `channel` selects left, right, mid or side. Both levels must reach −120 dBFS. Up to 16 distinct ranges per test share one filter bank. Case `fft` defaults to 4096.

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

Automatic stress tests and `mud bench` play a repeated chord with retriggers, sustain and expression when MIDI is enabled. Sidechains receive a separate key signal. Inspect `silent`, `midi_events_per_cycle` and `sidechain_active`. A silent pass only checks numerical behavior. Confirm sound with a named test. Bench reports `output_peak` and `over_full_scale_frames` across measured blocks.

On macOS, `mud bench` schedules each callback at the audio rate. `deadline_misses` includes late wakeups. Check `kernel_deadline_misses` for elapsed processing time alone. Use `--unpaced` for consecutive callbacks, the default on other platforms. The JSON field `realtime` records the mode.

`mud test FILE --out worst.wav` writes the float stereo output of the highest-peak automation run. Inspect `--fields stress` for the peak frame and channel, noise seed and amplitude, initial settings, targets and exact change frame. The raw WAV includes latency. `mud analyze worst.wav --at SECONDS` measures a neighborhood.

Use the reported case, e.g. `mud test FILE --replay 48000/31 --out again.wav`. Use `48000/31/stereo` for independent channels. A replay runs only that case. Effects reading the other channel test both layouts automatically. Keep the parameter order, ranges and latency unchanged to repeat the same stimulus across DSP edits. The stress peak is a sample peak across a finite set of cases. It gives no upper bound on true peak. Check real signals too.

## Fields

Search without audio first. `mud find compare gain` finds paths and example flags. `mud find analyze fields` lists top-level keys. `[]` means an array. Fields can depend on options or be null.

`--json` preserves measured values at full precision. `--full` expands arrays. An explicit `--budget N` still limits stdout. `--fields metrics.lufs,metrics.true_peak_dbtp` selects render metrics. For `analyze` the same fields are top level. Use `--save out/file.json` to store the complete result.

For a column use `--fields points.hz,points.dbfs`. Results follow row order, including null readings. An explicit number selects one row, e.g. `points.0.dbfs`. Nested columns work too, e.g. `points.reference.dbfs`. Get all parameter IDs and defaults with `mud inspect FILE --json --fields params.id,params.default`. Selected columns include every row. An absent key on any row raises an error.

## Experiments

```sh
mud probe FILE --hz 440,3200,12000,16000 --db -24,-12 --plot out/gain.png
mud probe FILE --hz 440,3200,12000 --together --db -18 --rate 44100,48000,96000,192000
mud probe FILE --hz 5100 --db -3 --window 0.003..0.015,0.5..0.58
mud compare a.wav b.wav --window 0.103..0.115,0.6..0.68 --plot out/burst.png
mud sweep FILE --vary mix=0,0.5,1 --input out/dry.wav --plot out/grid.png --save out/grid.json
mud render FILE --signal impulse --seconds 6 --out out/ir.wav
mud decay out/ir.wav --plot out/decay.png
mud decay out/ir.wav --period-ms 410 --start-ms 400 --plot out/repeats.png
```

## Probe

- `probe` settles for 0.25 s and measures 0.25 s after compensating declared latency. Use `--warmup` and `--seconds` to change this. A regression at each exact frequency gives left and right gain and phase. `--db` is peak dBFS per sine. Separate passes also return left-channel THD and THD+N in dB relative to the fundamental. `--together` fits simultaneous sines jointly. Their sum can exceed full scale. Use the same tone set at several levels for dynamic processors. `--fields rows.1.left.gain_db,rows.1.right.gain_db` selects the second measurement.

## Attack windows

- Use `--window START..END,START..END` in seconds to compare an attack and a held note. Each interval includes its first sample and excludes its last. `probe` drives continuously from t=0 through all intervals. Use windows in place of `--warmup` and `--seconds`. Explicit frequencies need at least three cycles per interval. For several rates `--rate 44100,48000,192000` runs the same tone set below their shared Nyquist. Rows follow rate, level, setting, interval, then frequency.

## Bands

`mud compare dry.wav wet.wav --bands 3000..5000,11000..18500` measures stereo RMS change in two passbands, in Hz. Align the renders first. Each range uses the `focus` filter, with four-bin cosine shoulders outside the edges and `--fft 4096` by default. Overlapping filters share energy. Use `--fields bands.gain_db` for all changes, `bands.0.a.rms_dbfs` for the first dry level. B−A measures the raw residual. Band gain is null if either component is below −120 dBFS RMS. Correlation uses the same gate for stereo RMS. Add `--window 0.1..0.13,0.3..0.5` to measure the filtered audio in sample-aligned regions. Rows follow band order, then window order. `--plot change.png` includes measured levels and the residual map.

## Compare

- `compare` with `--window` measures actual RMS gain (B/A) on aligned recordings, plus L, R, mid, side, peak, difference and correlation. Select `--fields windows.0.gain_db,windows.1.gain_db` or `windows.0.a.peak_dbfs`. A silent numerator or denominator makes gain null. Local queries skip file-wide analysis unless you ask for it with `--hz`, `--plot`, `--match`, `--save`, `--full` or other fields.

## Sweep

- `sweep` runs the same input across control settings. Use your own parameter names in `--vary`. Each repeated flag adds a dimension. Both commands support `--set id=value` and `--vary id=a,b,c`. They reset the processor between conditions. `sweep` reports loudness, peak, stereo and clipping extremes. `--save` keeps every row. The default input is the ten-second stereo demo.

## Decay

`mud decay ir.wav` reports peaks, spacing and remaining energy. `crossings.db60.elapsed_ms` measures a crossing from onset. For repeats, `--period-ms` gives `periods.step_db`, `periods.balance_db` (R−L) and `periods.centroid_hz`. `--start-ms` counts from the file start.

`mud decay ir.wav --rt60` takes a clean room impulse response. Arrival is the first sample above −80 dB relative to each channel’s peak. T20 and T30 estimate reverberation time by extrapolating a 60 dB drop from −5 to −25 or −35 dB of reverse-integrated stereo energy, broadband and in reverse-filtered octave bands. Null indicates insufficient span, too few samples, R² below 0.98 or too much energy in the last 50 ms. Use `mud find decay rt60` for fields.

## Tables

For these commands, `--plot` is optional. In JSON summaries `probe` uses a compact `table` for several measurements. Its first column indexes `groups_dbfs_settings`. For rate and time grids it indexes `groups_dbfs_settings_rate_start_s_end_s`. `decay_ms` abbreviates the full `crossings` object. `--fields`, `--save` and `--json --full` use the full result.

## Presets

For native plugins see [Preset bank](views.md#preset-bank).

```sh
mud sweep FILE --presets bank.json --input keys.wav --input drums.wav --clips out/pairs --save out/matrix.json
```

Use `[{"name":"Dry","set":{"mix":0}},{"name":"Wet","set":{"mix":1}}]` in `bank.json`. Each `set` maps IDs to numbers or choice names like `"quality":"Eco"`. Missing controls stay at defaults. A fixed `--set` can supply an ID absent from the whole bank. Choose named presets or a `--vary` grid. You can mix WAVs with generated audio in the same batch, e.g. `--input keys.wav --signal demo --signal pink --signal two-tone`. WAVs run first in their input order at the file rates, then generated signals run in their signal order. In a mixed batch `--amp`, `--freq`, `--seed` and `--rate` apply to generated audio. `--seconds` and `--tail` apply to every source.

## Mono compatibility

`mud sweep FILE --presets bank.json --input dry.wav --fields worst_mono` finds the preset and interval with the largest mono loss. `worst_mono.row` indexes the zero-based rows. `start_s` and `end_s` bound the interval. `mono_null` means complete cancellation. `mono_loss_db` is the loss for the entire clip.

Use `--fields rows.settings,rows.worst_mono` for individual presets. Sweep plots show whole-clip values as circles and worst intervals as diamonds. The same measurement is available in `mud analyze wet.wav --fields dynamics.worst_mono`. The grid uses consecutive 100 ms intervals including a shorter final one and ignores RMS below −60 dBFS. No qualifying loss gives null.

## Clips

Each row starts with a reset. Rows follow input order, then bank order. `--clips` needs a new directory. `001-002.wav` plays input 1 dry then matched through preset 2, centered near the dry peak. Query `--fields ranges.lufs_delta,clipped_settings,faults` to find gain changes and faults. `lufs_delta` is wet minus dry, `match_gain_db` is the adjustment applied to wet during audition. A short clip uses RMS if integrated loudness is unavailable. `--save` includes every row in `rows`.
