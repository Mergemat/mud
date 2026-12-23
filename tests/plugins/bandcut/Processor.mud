// A local peak on either side opens the same cut in both channels.
fn linked(bin, k) {
    max(bin.mag_at(k), bin.other_mag_at(k))
}

fn gate(level, threshold) {
    clamp((level - threshold) / threshold, 0, 1)
}

state reduction = 0

@spectral(fft: 2048, overlap: 4)
fn process(bin, ctx) {
    let threshold = lerp(0.009, 0.001, sensitivity)
    // Hold the cut across the whole lobe as a tone moves between bins.
    let center = max(linked(bin, bin.index), max(linked(bin, bin.index - 1), linked(bin, bin.index + 1)))
    let inner = max(linked(bin, bin.index - 2), linked(bin, bin.index + 2))
    let outer = max(linked(bin, bin.index - 3), linked(bin, bin.index + 3))
    let shoulders = max(gate(inner, threshold) * 0.75, gate(outer, threshold) * 0.25)
    let target = max(gate(center, threshold), shoulders)
    let rise = 1 - exp(-(ctx.hop / 8ms))
    let fall = 1 - exp(-(ctx.hop / release))
    let coeff = if target > reduction { rise } else { fall }
    reduction = lerp(reduction, target, coeff)

    let distance = abs(bin.freq - focus) / focus
    let band = clamp(2 - 5 * distance / span, 0, 1)
    lerp(1, gain(-depth * reduction * band), mix)
}
