// Exercise independent live and bounce selectors with a predictable mask.
plugin QualityGrid {
    code: "Qgrd",
    oversample: rate,
    offline_oversample: exportRate,
}

params {
    mix           = 1      in 0..1
    rate          = Off    { Off: 1, Double: 2, Quad: 4 }                       { label: "Live rate" }
    window        = Fine   { Short: 512, Medium: 1024, Fine: 2048, Deep: 4096 } { label: "Live FFT size" }
    density       = Normal { Normal: 4, Fast: 8, Dense: 16 }                    { label: "Live overlap" }
    exportRate    = Quad   { Off: 1, Double: 2, Quad: 4 }                       { label: "Bounce rate" }
    exportWindow  = Deep   { Short: 512, Medium: 1024, Fine: 2048, Deep: 4096 } { label: "Bounce FFT size" }
    exportDensity = Fast   { Normal: 4, Fast: 8, Dense: 16 }                    { label: "Bounce overlap" }
}

@spectral(fft: window, offline_fft: exportWindow, overlap: density, offline_overlap: exportDensity)
fn cut(bin) {
    if abs(bin.freq - 3200Hz) < 500Hz { gain(-9dB) } else { 1 }
}

fn process(x) {
    lerp(x, x |> cut, mix)
}
