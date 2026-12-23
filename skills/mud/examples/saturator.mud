// 4x oversampled asymmetric saturator with hoisted gain compensation and 14 Hz DC blocker.
plugin Saturator { code: "Msat", oversample: 4 }

params {
    drive = 12dB in 0dB..30dB  { smooth: 12ms }
    bias  = 0.2  in -0.5..0.5  { smooth: 15ms }
    mix   = 0.8  in 0..1
    trim  = 0dB  in -24dB..6dB { label: "Output" }
}

state dc = 0

fn shape(x, off) {
    tanh(x + off) - tanh(off)
}

fn process(x, ctx) {
    let k = gain(drive)
    let inv = 1 / sqrt(k)
    let dc_alpha = 1 - exp(-tau * (14Hz / ctx.rate))
    let out_gain = gain(trim)

    let shaped = shape(x * k, bias) * inv
    dc += dc_alpha * (shaped - dc)
    let wet = tap("wet", shaped - dc)
    lerp(x, wet, mix) * out_gain
}
