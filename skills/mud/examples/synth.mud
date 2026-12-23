// MIDI-driven stereo synth voice (C4/E4/G4 triad keys 60/64/67 + CC1 brightness).
// Each `voice()` call site owns a private envelope and phasor automatically.
plugin Synth { code: "Msyn", tail: 2s }

params {
    cutoff  = 2400Hz in 200Hz..12000Hz { smooth: 15ms, label: "Brightness" }
    detune  = 0.004  in 0..0.02
    release = 180ms  in 20ms..1000ms   { smooth: 0ms }
    level   = -6dB   in -36dB..0dB
}

fn voice(midi, ctx, key, freq, att_p, rel_p, spread) {
    state env = 0
    state osc = phasor()
    let vel = midi.note(key)
    let pole = if vel > env { att_p } else { rel_p }
    env = vel + pole * (env - vel)
    let saw = osc.step(freq * (1 + spread * (ctx.channel * 2 - 1))) * 2 - 1
    saw * env
}

state lp = 0

fn process(midi, ctx) {
    let att_p = exp(-1 / (ctx.rate * 4ms))
    let rel_p = exp(-1 / (ctx.rate * release))
    let mod_hz = cutoff * (1 + 2 * midi.cc(1))
    let lp_a = 1 - exp(-tau * (min(mod_hz, ctx.rate * 0.45) / ctx.rate))
    let out_g = gain(level)

    let sum = voice(midi, ctx, 60, 261.6256Hz, att_p, rel_p, detune)
            + voice(midi, ctx, 64, 329.6276Hz, att_p, rel_p, detune)
            + voice(midi, ctx, 67, 391.9954Hz, att_p, rel_p, detune)
    lp += lp_a * (sum * 0.45 - lp)
    tanh(lp) * out_g
}
