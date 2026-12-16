// Keep stereo placement by applying a common mask to both channels.
// Each bin carries its own envelope from one overlapping frame to the next.
state reduction = 0;
fn smoothstep(x: Float) -> Float {
    let t = clamp(x, 0, 1);
    return t * t * (3 - 2 * t);
}

// Both channels see the same immutable pair of spectra.
fn linked(k: Float) -> Float {
    return max(binMag(k), otherBinMag(k));
}

spectral 2048 {
    // Estimate the local background at two distances, outside the main lobe.
    let hopBins = clamp(bin * 0.037, 3, 24);
    let lowNear = linked(bin - hopBins);
    let highNear = linked(bin + hopBins);
    let lowFar = linked(bin - 2 * hopBins);
    let highFar = linked(bin + 2 * hopBins);
    let background = (lowNear + highNear + lowFar + highFar) * 0.25;
    let level = max(magnitude, otherMagnitude);
    let threshold = lerp(4.5, 1.15, sensitivity);
    let excess = (level - threshold * background) / (level + 0.00008);
    let prominence = smoothstep(excess * 1.25);
    let gate = smoothstep(level / lerp(0.006, 0.0006, sensitivity));

    // Shape the focus region in octaves. The release constant is in seconds
    // of wall time regardless of sample rate, FFT size or host block length.
    let distance = abs(log2(max(frequency, 20Hz) / focus)) / span;
    let zone = 1 - smoothstep(distance);
    let target = gate * prominence * zone;
    // Only the choice varies by bin. Reuse both coefficients across the hop.
    let attackFactor = 1 - exp(-(hop / 9ms));
    let releaseFactor = 1 - exp(-(hop / release));
    let factor = select(target > reduction, attackFactor, releaseFactor);
    reduction = lerp(reduction, target, factor);
    mask = lerp(1, gain(-depth * reduction), mix);
}
