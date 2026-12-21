// A local peak on either side opens the same cut in both channels.
fn linked(k: Float) -> Float {
    return max(binMag(k), otherBinMag(k));
}

fn gate(level: Float, threshold: Float) -> Float {
    return clamp((level - threshold) / threshold, 0, 1);
}

state reduction = 0;
spectral 2048 {
    let threshold = lerp(0.009, 0.001, sensitivity);
    // Hold the cut across the whole lobe as a tone moves between bins.
    let center = max(linked(bin), max(linked(bin - 1), linked(bin + 1)));
    let inner = max(linked(bin - 2), linked(bin + 2));
    let outer = max(linked(bin - 3), linked(bin + 3));
    let shoulders = max(gate(inner, threshold) * 0.75, gate(outer, threshold) * 0.25);
    let target = max(gate(center, threshold), shoulders);
    let rise = 1 - exp(-(hop / 8ms));
    let fall = 1 - exp(-(hop / release));
    reduction = lerp(reduction, target, select(target > reduction, rise, fall));

    let distance = abs(frequency - focus) / focus;
    let band = clamp(2 - 5 * distance / span, 0, 1);
    mask = lerp(1, gain(-depth * reduction * band), mix);
}
