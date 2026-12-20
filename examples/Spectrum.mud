// Tame narrow resonances near a chosen frequency without dimming the whole band.
plugin Spectrum "Spc7" {
    param focus: Hz = 3200Hz in 200Hz..16000Hz smooth 30ms;
    param depth: dB = 9dB in 0dB..24dB smooth 20ms;
    param release: ms = 120ms in 10ms..500ms smooth 20ms;

    // Both channels use the same detector so the image stays centered.
    fn level(k: Float) -> Float {
        return max(binMag(k), otherBinMag(k));
    }

    // MUD keeps a separate envelope for every bin and reconstructs the
    // signal after each frame. A mask of 1 preserves magnitude and phase.
    state reduction = 0;
    spectral 2048 {
        let peak = level(bin);
        let neighbors = 0.5 * (level(bin - 4) + level(bin + 4));
        let prominence = clamp((peak - 2 * neighbors) / (peak + 0.0001), 0, 1);
        let octaves = log2(max(frequency, 1Hz) / focus);
        let target = prominence * max(0, 1 - octaves * octaves);
        let time = select(target > reduction, 8ms, release);
        reduction = lerp(reduction, target, 1 - exp(-hop / time));
        mask = gain(-depth * reduction);
    }
}
