plugin Orbit { code: "Orbt", oversample: 4, view: "orbit/View.mudx" }

params {
    drive = 8dB  in 0dB..24dB { smooth: 12ms }
    mix   = 0.65 in 0..1      { smooth: 12ms }
}

fn process(x) {
    let k = gain(drive)
    let inv = 1 / sqrt(k)
    lerp(x, tanh(x * k) * inv, mix)
}
