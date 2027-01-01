# Blood DSP Reference (`mud` Library)

Every MUD plugin automatically depends on the bundled `mud` package.

## Plugin Trait & Lifecycle

```blood
pub trait mud.Plugin {
    fn spec() -> mud.PluginSpec
    fn new() -> Self
    fn prepare(mut p: Self, rate: f64)
    fn reset(mut p: Self)
    fn process(mut p: Self, mut ctx: mud.Frame)
}
```

- `spec()` returns plugin identity, parameters, oversampling factor (`1 | 2 | 4 | 8`), latency, MIDI/sidechain flags, observations, and factory presets.
- `prepare(mut p, rate)` runs off the audio thread at the effective rate (`host_rate * oversample`). Pre-allocate delay lines, STFTs, convolvers, and buffers here.
- `reset(mut p)` clears all DSP state without changing sample rate or reallocating.
- `process(mut p, mut ctx)` runs per-sample on the audio thread (zero heap allocations). Read `ctx.left` / `ctx.right` and write processed samples back to `ctx.left` / `ctx.right`.

## `mud.Frame` API

| Member | Type | Description |
|---|---|---|
| `ctx.left`, `ctx.right` | `f64` | Stereo input/output sample |
| `ctx.side_left`, `ctx.side_right` | `f64` | External sidechain input (`sidechains > 0`) |
| `ctx.rate` | `f64` | Processing sample rate (`base_rate * oversample`) |
| `ctx.bpm`, `ctx.has_tempo`, `ctx.beat_ms()` | `f64` / `bool` | Host tempo & beat duration in ms |
| `ctx.ppq`, `ctx.offline` | `f64` / `bool` | Song position & offline bounce flag |
| `ctx.param(i)` / `ctx.param_bool(i)` | `f64` / `bool` | Smoothed value of parameter index `i` |
| `ctx.note(key)` / `ctx.cc(num)` | `f64` | MIDI note velocity / CC normalized `0..1` |
| `ctx.pitch_bend()` / `ctx.aftertouch()` | `f64` | Pitch bend (`-1..1`) / channel pressure (`0..1`) |
| `ctx.observe(i, v)` / `ctx.tap(i, l, r)` | `()` | Publish readout value or `--tap` audio |
| `ctx.send_note(ch, k, vel)` / `ctx.send_cc(ch, cc, v)` | `()` | Emit MIDI (`midi_out: true`) |

## Built-in DSP Primitives

- **Math**: `db_to_gain`, `gain_to_db`, `midi_to_hz`, `ms_to_samples`, `one_pole_coeff`, `one_pole_pole`, `freq_coeff`, `clamp`, `lerp`, `smoothstep`, `fract`, `fmod`, `soft_clip`, `sanitize`.
- **Oscillators & Envelopes**: `Phasor` (`.step`, `.sine`, `.saw`, `.square`, `.triangle`), `Adsr`, `EnvelopeFollower`, `Smoothed`, `Noise`.
- **Filters**: `OnePole`, `DcBlocker`, `Biquad` (lowpass, highpass, bandpass, notch, peaking, low_shelf, high_shelf, allpass), `Svf` (Cytomic TPT state-variable filter).
- **Time & Space**: `DelayLine` (`.read`, `.read_cubic`, `.read_samples`, `.read_cubic_samples`, `.push`), `Allpass`, `Comb`.
- **Spectral & Convolution**: `Fft`, `Stft` (Hann overlap-add, `.tick(x) { mut s => ... }`, latency = `fft_size`), `Convolver` (zero-latency partitioned FFT convolver).
