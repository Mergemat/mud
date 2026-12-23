plugin Halo {
    code: "Mhal",
    oversample: quality,
    offline_oversample: 8,
    view: "halo/View.mudx",
}

params {
    drive   = 7dB  in 0dB..24dB { smooth: 12ms }
    mix     = 0.68 in 0..1      { smooth: 12ms }
    quality = High { Eco: 1, High: 4, Ultra: 8 }
}

fn process(x) {
    let k = gain(drive)
    let inv = 1 / sqrt(k)
    let pushed = x * k
    let wet = tanh(pushed)
    let _ = tap("attenuation", abs(pushed) - abs(wet))
    lerp(x, wet * inv, mix)
}
