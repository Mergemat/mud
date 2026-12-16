# Audio

Replace FILE with the plugin entry path. The CLI accepts physical parameter values without unit suffixes. All time flags use seconds. Repeated `--set` and `--at` flags set initial values and exact automation times. WAV output is stereo float32.

```sh
wave generate demo --seconds 10 --out out/dry.wav
wave render FILE --input out/dry.wav --out out/wet.wav
wave compare out/dry.wav out/wet.wav --match out/matched.wav
wave analyze out/matched.wav
wave listen out/matched.wav --offset 1 --seconds 3 --out out/clip.wav
wave render FILE --signal sine --freq 1000 --amp 0.25 --out out/tone.wav
wave harmonics out/tone.wav --freq 1000
wave spectrum out/tone.wav --hz 3000
wave spectrogram out/wet.wav --save out/bins.json
wave response FILE --hz 1000
wave bench FILE --rate 48000 --block 128 --automate
```

Sources include impulse, sine, two-tone, sweep, noise, pink, square, silence and an original stereo demo. Set `--tail` to append silence, or `--tap NAME` to monitor a declared observation. Analysis reports integrated loudness, true peak, correlation and clipping. Match scales B to the loudness of A and can exceed full scale. Listen at a comfortable level. Compare assumes aligned signals. Response is a finite dual-mono impulse measurement. A nonlinear or modulated effect has no single fixed transfer function. Harmonics requires a steady tone. Benchmark times cover the native stereo kernel.

Optional `Name.test.json` sits beside `Name.wave`. Each case specifies an input and inclusive metric bounds. Adapt the bounds to your effect.

```json
[{"name":"finite demo","signal":"demo","seconds":3,"expect":{"faults":[0,0],"clipped_samples":[0,0]}}]
```

Additional case keys are `rate`, `block`, `amp`, `freq`, `tap`, `set` (array, e.g. `["level=-3"]`) and `at` (array, e.g. `["1:level=-6"]`). Use `wave test FILE` to run all cases plus the built-in checks.

`--json` selects JSON, `--json --full` expands raw arrays. `--fields metrics.lufs,metrics.true_peak_dbtp` selects render metrics. For `analyze` the same fields are top level. Use `--save out/file.json` to keep full precision without dumping bins into chat.
