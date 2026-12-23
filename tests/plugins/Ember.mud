// A deliberately asymmetric saturator, built from scalar operations.
// The antialiasing filters and host latency come from one declaration.
plugin Ember { code: "Wemb", oversample: 4 }

params {
    drive = 12dB in 0dB..30dB  { smooth: 15ms }
    bias  = 0.23 in -0.6..0.6  { smooth: 20ms }
    mix   = 0.78 in 0..1
    trim  = -3dB in -24dB..6dB { smooth: 15ms }
}

state dc = 0

fn bend(x, offset) {
    tanh(x + offset) - tanh(offset)
}

fn process(x, ctx) {
    let scale = gain(drive)
    let inv = 1 / sqrt(scale)
    let dc_alpha = 1 - exp(-tau * (14Hz / ctx.rate))
    let nonlinear = bend(x * scale, bias) * inv
    dc += dc_alpha * (nonlinear - dc)
    let wet = tap("wet", nonlinear - dc)
    lerp(x, wet, mix) * gain(trim)
}
