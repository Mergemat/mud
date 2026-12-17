# Native editor rehearsal

Use `mud rehearse` on macOS to inspect a packaged native VST3, drive its controls and compare rendered frames. The host loads the local product in a separate process with an offscreen, non-activating panel. It processes audio offline and delivers events inside the plugin's JUCE tree. It opens no DAW, posts no desktop input and uses no audio device. Run only plugins you trust.

## Take a screenshot

From this checkout, after `./mud setup`, run

```sh
./mud rehearse examples/Silt.mud --build --capture shots/silt \
  --signal sine --hz 750 --level 0.4 --set drive=12 --at 0.3 --json
```

For a view with shaders, a successful rehearsal reports `metal_draws`. Every captured
frame waits for each Metal layer to complete. Missing or failed draws stop the
command, including when an older plugin cannot confirm execution. Rebuild with
`--build`. Normal live playback still uses asynchronous GPU submission.

Open `shots/silt/000000.png`. Read `shots/silt/manifest.json` for the resized control bounds, displayed text, initial and final values, executed events and parameter values for each numbered frame. The terminal's `--json` result contains a short summary with the final values.

- `--build` compiles and packages first. Omit it for later runs with the same build. The default product directory is `dist`. Use `--out DIR` to select another. Rebuild after changing source or upgrading MUD.
- `--capture DIR` requires a new directory for every run. A failed action or assertion leaves the destination unpublished. A visual mismatch retains the output.
- `--size 900x560` sets the output dimensions. By default the scene uses its panel dimensions. Limits are 8192 per side and 16 megapixels. A different aspect ratio centers the scene with uniform scaling.
- Repeat `--set ID=VALUE` for initial values in parameter units. A choice accepts a label or its declared number. Set the host tempo with `--bpm`, default 120.
- `--input clip.wav` accepts mono or stereo WAV and resamples to 48 kHz. Short recordings receive trailing silence. Alternatively use `--signal` with `demo` (default), `sine`, `impulse`, `sweep`, `noise`, `stereo-noise`, `pink`, `square`, `two-tone` or `silence`. Generator level is a linear amplitude. Noise uses a fixed seed.
- `--at` is the absolute time of the first screenshot in seconds, default 0.2. The plugin processes the preceding audio so that analysis and effects have time to respond. Use a longer lead-in for history views.

## Replay input and capture a sequence

```sh
./mud rehearse examples/Orbit.mud --build --capture shots/orbit \
  --at 0 --duration 0.4 --fps 30 --script verification/native_view/orbit.json
```

This records 12 PNGs from `000000.png` through `000011.png` and the matching stereo float WAV in `audio.wav`. Add `--movie shots/orbit.mov` to encode a new movie from the files. The default frame rate is 30 and the supported range is 1–120. Lead-in and duration each support up to 120 seconds. Start with short runs because lossless frame sequences can be large.

For a positive duration, captures start at `--at` and continue at the chosen rate until the end of the interval, excluding the endpoint. Audio covers this same interval and includes the plugin's native latency. A single screenshot uses duration zero and saves the processed warmup as audio. With both times zero, the WAV contains one placeholder sample.

Use a JSON array for `--script FILE.json`. This example can run against `verification/native_actions/Actions.mud` with `--at 0.4`.

```json
[
  {"type":"set","id":"gainDb","value":-4},
  {"at":0.01,"type":"click","target":"saveA"},
  {"at":0.02,"type":"drag","target":"gainDb","dy":90,"duration":0.1},
  {"at":0.13,"type":"expect","id":"gainDb","value":-19},
  {"at":0.15,"type":"key","target":"mode","key":"right"},
  {"at":0.16,"type":"expect","id":"mode","value":"Dense"},
  {"at":0.20,"type":"click","target":"recallA"},
  {"at":0.21,"type":"expect","id":"gainDb","value":-4}
]
```

Actions use absolute audio seconds beginning at zero, including the lead-in. Missing `at` defaults to zero. Events at one sample execute in file order before capture. Plugin audio runs in blocks of up to 128 samples split at events, editor updates and captures. Animation and analysis use the audio timeline with updates at most 1/60 second apart. Keep the same script, frame rate and capture times for comparisons.

| Type | Fields and behavior |
| --- | --- |
| `click` | Send down and up. Use `"clicks":2` for double-click or `"right":true` for a secondary click. |
| `drag` | Move by `dx` and/or `dy` pixels over `duration` seconds, default 0.2. Movement is interpolated at 60 steps per second. |
| `down`, `move`, `up` | Specify an exact pointer path. One active gesture at a time. The component receiving down retains the drag until up. |
| `scroll` | Send wheel deltas `dx` and/or `dy`. For example, `{"type":"scroll","x":326,"y":194,"dy":1}` raises Orbit drive by 3 dB. |
| `key` | Send `key` to the specified control or the most recently pressed component. Examples include `right`, `home`, `enter`, `space` and individual letters. The target must handle the key. |
| `set` | Apply a parameter `id` and physical `value` through a host gesture. |
| `expect` | Fail on a mismatch between parameter `id` and physical `value`. The absolute `tolerance` defaults to 0.0001. |

Use output pixel coordinates `x`, `y` measured from the upper left, or use `target` for the center of a named control. Positive y points down. Targets use parameter IDs or action names such as `saveA` and `undo`. Use coordinates when several controls share an ID and for Canvas regions. The manifest lists interactive bounds in `scene.controls` and native Text, Value and Readout strings in `scene.labels`. Custom drawing inside a Canvas appears in the PNG. To exercise numeric entry, send `enter` to a dial and type individual keys into `entry.ID`, ending with another `enter`. The [control example](../verification/native_view/actions.json) includes a complete sequence. Pointer and key events accept boolean `shift` and `alt` modifiers. See [the Orbit script](../verification/native_view/orbit.json) for wheel, drag and reset assertions.

## Compare pixels

Replay an earlier capture with the original inputs and a fresh destination.

```sh
./mud rehearse examples/Orbit.mud --capture shots/repeat \
  --at 0 --duration 0.4 --fps 30 --script verification/native_view/orbit.json \
  --baseline shots/orbit --json
```

Each requested PNG is compared with the corresponding baseline image. The default requires exact equality. `--tolerance N` allows up to N levels of difference in each 8-bit channel. The manifest records the maximum delta, number of affected pixels across all frames, number of failed frames and first differing filename. A pixel difference above tolerance returns a failing exit status and writes `difference.png` with changed pixels highlighted in the first mismatching frame. Reuse the same macOS, fonts and GPU for exact image comparisons.

For both AU and VST3 automation, state and bypass checks, use `./mud validate examples/Silt.mud --editor`. For an end-to-end rehearsal test, run `python3 verification/native_view/check.py` after setup. The test creates temporary products and exercises resampling, control edits, Canvas gestures, repeated audio and frames, rejected scripts and an intentional visual mismatch.
