// Linked stereo 2048-point STFT spectral gate.
// Each 2048-point real FFT has 1025 bins per channel, including DC and Nyquist.
plugin SpectralGate { code: "Msgt" }

params {
    threshold = -36dB in -72dB..0dB   { smooth: 15ms }
    floor     = -24dB in -60dB..0dB   { smooth: 15ms }
    release   = 90ms  in 10ms..400ms  { smooth: 0ms }
    mix       = 1     in 0..1         { smooth: 15ms }
}

state gain_state = 1

fn linked(bin, k) {
    max(bin.mag_at(k), bin.other_mag_at(k))
}

@spectral(fft: 2048, overlap: 4)
fn process(bin, ctx) {
    let thresh = gain(threshold)
    let floor_g = gain(floor)
    let att = 1 - exp(-(ctx.hop / 6ms))
    let rel = 1 - exp(-(ctx.hop / release))

    // Track 3-bin lobe peak across both channels so off-center tones pass cleanly
    let level = max(linked(bin, bin.index), max(linked(bin, bin.index - 1), linked(bin, bin.index + 1)))
    let open = clamp((level - thresh * 0.5) / max(thresh * 0.5, 1e-6), 0, 1)
    let target = lerp(floor_g, 1, open)
    let coeff = if target > gain_state { att } else { rel }
    gain_state = lerp(gain_state, target, coeff)
    lerp(1, gain_state, mix)
}
