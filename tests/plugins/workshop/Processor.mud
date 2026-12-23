params {
    split = 600Hz in 80Hz..5000Hz { smooth: 15ms, label: "Crossover" }
    drive = 6dB   in 0dB..24dB
    depth = 0     in 0..1         { smooth: 15ms, label: "Motion" }
    route = Upper { Lower: 0, Upper: 1 } { label: "Target" }
    mix   = 0.6   in 0..1
}

state lfo = phasor()

fn process(x, ctx) {
    let pole = exp(-tau * (split / ctx.rate))
    let bass = low(x, pole)
    let air = x - bass
    let motion = depth * sin(tau * lfo.step(0.5Hz)) * 0.5
    let bottom = compress(bass, 0.25, ctx) * (1 + (1 - route) * motion)
    let top = compress(air, 0.125, ctx) * (1 + route * motion)
    let wet = tap("wet", tanh(gain(drive) * (bottom + top)))
    lerp(x, wet, mix)
}
